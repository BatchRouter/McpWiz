mod platform;
#[cfg(test)]
mod tests;

use std::{
    env,
    ffi::OsString,
    fs::{self, Metadata},
    io,
    path::{Component, Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::Mutex,
};
use tokio_util::sync::CancellationToken;

pub(crate) const MAX_OUTPUT: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    Space,
    Search,
    Copy,
    Zip,
    Grep,
    Hash,
    Watch,
}

impl Backend {
    pub(crate) const ALL: [Self; 7] = [
        Self::Space,
        Self::Search,
        Self::Copy,
        Self::Zip,
        Self::Grep,
        Self::Hash,
        Self::Watch,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Space => "SpaceWiz",
            Self::Search => "SearchWiz",
            Self::Copy => "CopyWiz",
            Self::Zip => "ZipWiz",
            Self::Grep => "GrepWiz",
            Self::Hash => "HashWiz",
            Self::Watch => "WatchWiz",
        }
    }

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Space => "spacewiz",
            Self::Search => "searchwiz",
            Self::Copy => "copywiz",
            Self::Zip => "zipwiz",
            Self::Grep => "grepwiz",
            Self::Hash => "hashwiz",
            Self::Watch => "watchwiz",
        }
    }

    pub(crate) const fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Space => &["spacewiz-scan", "swz"],
            Self::Search => &["searchwiz-cli", "srw"],
            Self::Copy => &["copywiz", "cwz"],
            Self::Zip => &["zwz"],
            Self::Grep => &["grepwiz"],
            Self::Hash => &["hashwiz"],
            Self::Watch => &["watchwiz"],
        }
    }
}

#[derive(Clone)]
pub(crate) struct Runtime {
    root: PathBuf,
    root_handle: Arc<same_file::Handle>,
    allow_write: bool,
    executables: [Option<PathBuf>; Backend::ALL.len()],
    write_lock: Arc<Mutex<()>>,
    timeout: Duration,
    max_tree_entries: u32,
}

pub(crate) struct RunOutput {
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) status: ExitStatus,
}

impl Runtime {
    pub(crate) fn new(
        root: &Path,
        allow_write: bool,
        overrides: [Option<PathBuf>; Backend::ALL.len()],
        timeout: Duration,
        max_tree_entries: u32,
    ) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("Cannot resolve --root: {error}"))?;
        if !root.is_dir() {
            return Err(String::from("--root must be an existing directory."));
        }
        let root_handle = same_file::Handle::from_path(&root)
            .map_err(|error| format!("Cannot open the workspace root: {error}"))?;
        let path = env::var_os("PATH").unwrap_or_default();
        let mut executables = [const { None }; Backend::ALL.len()];
        for (backend, override_path) in Backend::ALL.into_iter().zip(overrides) {
            let executable = match override_path {
                Some(path) => Some(native_executable(&path).ok_or_else(|| {
                    format!(
                        "--{} must point to an existing absolute native executable.",
                        backend.id()
                    )
                })?),
                None => env::split_paths(&path)
                    .filter(|directory| directory.is_absolute())
                    .find_map(|directory| {
                        backend.aliases().iter().find_map(|name| {
                            let path = directory.join(format!("{name}{}", env::consts::EXE_SUFFIX));
                            native_executable(&path)
                        })
                    }),
            };
            executables[backend as usize] = executable;
        }
        Ok(Self {
            root,
            root_handle: Arc::new(root_handle),
            allow_write,
            executables,
            write_lock: Arc::new(Mutex::new(())),
            timeout,
            max_tree_entries,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn allow_write(&self) -> bool {
        self.allow_write
    }

    pub(crate) fn available(&self, backend: Backend) -> bool {
        self.executables[backend as usize].is_some()
    }

    pub(crate) async fn supports_copy_sync_preview(&self) -> bool {
        if !self.available(Backend::Copy) {
            return false;
        }
        let args = ["sync".into(), "--help".into()];
        let cancel = CancellationToken::new();
        let help = tokio::time::timeout(
            Duration::from_secs(2),
            self.run(Backend::Copy, &args, cancel),
        )
        .await;
        matches!(help, Ok(Ok(response)) if String::from_utf8_lossy(&response.stdout)
            .split_ascii_whitespace()
            .any(|token| token == "--dry-run"))
    }

    pub(crate) fn write_lock(&self) -> &Mutex<()> {
        &self.write_lock
    }

    pub(crate) fn read_path(&self, input: &str) -> Result<PathBuf, String> {
        let (path, _) = self.existing_path(user_path(input)?)?;
        Ok(path)
    }

    pub(crate) fn read_tree(
        &self,
        input: &str,
        cancel: &CancellationToken,
    ) -> Result<PathBuf, String> {
        let (path, metadata) = self.existing_path(user_path(input)?)?;
        if !metadata.is_dir() {
            return Ok(path);
        }

        let deadline = Instant::now() + self.timeout;
        let mut entries = 0;
        // Keep directory iterators along the current traversal path.
        let read_dir = |directory: &Path| {
            fs::read_dir(directory).map_err(|error| format!("Cannot read input directory: {error}"))
        };
        let mut stack = vec![read_dir(&path)?];
        while let Some(directory) = stack.last_mut() {
            if cancel.is_cancelled() {
                return Err(String::from("Tool call cancelled."));
            }
            if Instant::now() >= deadline {
                return Err(String::from(
                    "Input directory exceeds the tree validation limit.",
                ));
            }
            let Some(entry) = directory.next() else {
                stack.pop();
                continue;
            };
            entries += 1;
            if entries > self.max_tree_entries {
                return Err(String::from(
                    "Input directory exceeds the tree validation entry limit.",
                ));
            }
            let entry = entry.map_err(|error| format!("Cannot read input entry: {error}"))?;
            if !platform::normal_path_part(&entry.file_name()) {
                return Err(String::from(
                    "The input directory contains a special path name.",
                ));
            }
            let entry_path = entry.path();
            let child = inspect(&entry_path, &metadata, None)?;
            if child.is_dir() {
                stack.push(read_dir(&entry_path)?);
            }
        }
        Ok(path)
    }

    pub(crate) fn new_path(&self, input: &str) -> Result<PathBuf, String> {
        self.new_relative_path(user_path(input)?)
    }

    fn new_relative_path(&self, relative: &Path) -> Result<PathBuf, String> {
        if !self.allow_write {
            return Err(String::from("Writing requires --allow-write."));
        }
        let filename = relative
            .file_name()
            .ok_or_else(|| String::from("Choose a new path within the workspace."))?;
        let parent = relative.parent().expect("a relative filename has a parent");
        let (parent, metadata) = self.existing_path(parent)?;
        if !metadata.is_dir() {
            return Err(String::from(
                "The output parent must be an existing directory.",
            ));
        }
        let path = parent.join(filename);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
            Ok(_) => Err(String::from("The output path already exists.")),
            Err(error) => Err(format!("Cannot inspect the output path: {error}")),
        }
    }

    pub(crate) fn publish_new(&self, source: &Path, destination: &Path) -> Result<(), String> {
        let relative = |path: &Path| {
            path.strip_prefix(&self.root)
                .map(Path::to_path_buf)
                .map_err(|_| String::from("Publication must stay within the workspace."))
        };
        let destination = self.new_relative_path(&relative(destination)?)?;
        let (source, _) = self.existing_path(&relative(source)?)?;
        platform::rename_no_replace(&source, &destination).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                String::from("The output path already exists.")
            } else {
                format!("Cannot publish the new output safely: {error}")
            }
        })
    }

    fn existing_path(&self, relative: &Path) -> Result<(PathBuf, Metadata), String> {
        let mut path = self.root.clone();
        let root_metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Cannot inspect the workspace root: {error}"))?;
        if links_or_reparse(&root_metadata) || !root_metadata.is_dir() {
            return Err(String::from(
                "The configured workspace root is no longer a directory.",
            ));
        }
        let current_root = same_file::Handle::from_path(&path)
            .map_err(|error| format!("Cannot open the workspace root: {error}"))?;
        if current_root != *self.root_handle {
            return Err(String::from(
                "The configured workspace root has been replaced.",
            ));
        }
        let mut metadata = root_metadata.clone();
        for component in relative.components() {
            match component {
                Component::CurDir => continue,
                Component::Normal(name) => path.push(name),
                _ => return Err(String::from("Use a workspace-relative path without '..'.")),
            }
            metadata = inspect(&path, &root_metadata, Some(relative))?;
        }
        Ok((path, metadata))
    }

    pub(crate) async fn run(
        &self,
        backend: Backend,
        args: &[OsString],
        cancel: CancellationToken,
    ) -> Result<RunOutput, String> {
        let executable = self.executables[backend as usize].as_ref().ok_or_else(|| {
            format!(
                "{} executable unavailable. Install it using the links from wiz_status, or set --{} to its absolute CLI path if your client cannot find it. Restart the client afterward.",
                backend.name(),
                backend.id()
            )
        })?;
        if cancel.is_cancelled() {
            return Err(String::from("Tool call cancelled."));
        }
        let scratch = tempfile::tempdir()
            .map_err(|error| format!("Cannot create a private temporary directory: {error}"))?;
        let mut command = Command::new(executable);
        command
            .args(args)
            .current_dir(scratch.path())
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        platform::prepare(&mut command, scratch.path());
        if backend == Backend::Zip {
            command.env("ZIPWIZ_7Z", "").env("ZIPWIZ_RAR", "");
        }
        let name = backend.name();
        let mut child = command
            .spawn()
            .map_err(|error| format!("Cannot start {name}: {error}"))?;
        let tree = platform::ProcessTree::attach(&child)
            .map_err(|error| format!("Cannot supervise {name}: {error}"))?;
        let stdout = child.stdout.take().expect("backend stdout is piped");
        let stderr = child.stderr.take().expect("backend stderr is piped");
        let collect = async {
            tokio::try_join!(
                child.wait(),
                read_limited(stdout, "stdout"),
                read_limited(stderr, "stderr"),
            )
        };
        let result = tokio::select! {
            biased;
            () = cancel.cancelled() => Err(String::from("Tool call cancelled.")),
            result = tokio::time::timeout(self.timeout, collect) => match result {
                Ok(result) => result.map_err(|error| format!("{name}: {error}")),
                Err(_) => Err(format!("{name} exceeded the {} second timeout.", self.timeout.as_secs())),
            },
        };
        drop(tree);
        if result.is_err() {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
        let (status, stdout, stderr) = result?;
        if !status.success()
            && !matches!(
                (backend, status.code()),
                (Backend::Space, Some(2)) | (Backend::Grep, Some(1 | 2))
            )
        {
            let text = String::from_utf8_lossy(&stderr);
            let detail: String = text.trim().chars().take(1_024).collect();
            return Err(if detail.is_empty() {
                format!("{name} returned {status}.")
            } else {
                format!("{name} returned {status}: {detail}")
            });
        }
        Ok(RunOutput {
            stdout,
            stderr,
            status,
        })
    }
}

fn user_path(input: &str) -> Result<&Path, String> {
    if input.is_empty() || input.len() > 4096 || input.chars().any(char::is_control) {
        return Err(String::from(
            "Choose a nonempty workspace path of at most 4,096 bytes without control characters.",
        ));
    }
    let path = Path::new(input);
    for component in path.components() {
        match component {
            Component::CurDir => (),
            Component::Normal(part) if platform::normal_path_part(part) => (),
            _ => {
                return Err(String::from(
                    "Use a workspace-relative path without '..' or special names.",
                ));
            }
        }
    }
    Ok(path)
}

fn inspect(path: &Path, root: &Metadata, user_path: Option<&Path>) -> Result<Metadata, String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| match user_path {
        Some(path) => format!("Cannot inspect '{}': {error}", path.display()),
        None => format!("Cannot inspect input tree entry: {error}"),
    })?;
    if links_or_reparse(&metadata) {
        return Err(String::from(
            "Links and reparse points are outside the supported workspace paths.",
        ));
    }
    if !metadata.is_file() && !metadata.is_dir() {
        return Err(String::from(
            "Only regular files and directories are supported.",
        ));
    }
    if !platform::same_volume(root, &metadata) {
        return Err(String::from(
            "Workspace paths cannot cross a filesystem boundary.",
        ));
    }
    Ok(metadata)
}

fn links_or_reparse(metadata: &Metadata) -> bool {
    metadata.is_symlink() || platform::is_reparse(metadata)
}

fn native_executable(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !platform::native_extension(path) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let metadata = fs::metadata(&path).ok()?;
    (metadata.is_file() && platform::native_extension(&path) && platform::can_execute(&metadata))
        .then_some(path)
}

async fn read_limited(mut pipe: impl AsyncRead + Unpin, name: &str) -> io::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    (&mut pipe)
        .take((MAX_OUTPUT + 1) as u64)
        .read_to_end(&mut buffer)
        .await?;
    if buffer.len() > MAX_OUTPUT {
        return Err(io::Error::other(format!(
            "{name} exceeded the 2 MiB limit."
        )));
    }
    Ok(buffer)
}
