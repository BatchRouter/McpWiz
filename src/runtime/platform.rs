use std::{
    ffi::OsStr,
    fs::{self, Metadata},
    io,
    path::Path,
};

use tokio::process::{Child, Command};

#[cfg(unix)]
mod imp {
    use super::*;
    use std::{
        ffi::CString,
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
    };

    pub(super) fn windows_path_part(_: &OsStr) -> bool {
        true
    }

    pub(super) fn is_reparse(_: &Metadata) -> bool {
        false
    }

    pub(super) fn same_volume(parent: &Metadata, child: &Metadata) -> bool {
        parent.dev() == child.dev()
    }

    pub(super) fn native_extension(_: &Path) -> bool {
        true
    }

    pub(super) fn can_execute(metadata: &Metadata) -> bool {
        metadata.mode() & 0o111 != 0
    }

    pub(super) fn prepare(command: &mut Command, scratch: &Path) {
        command.env("TMPDIR", scratch).process_group(0);
    }

    pub(crate) struct ProcessTree(i32);

    impl ProcessTree {
        pub(crate) fn attach(child: &Child) -> io::Result<Self> {
            let group = child
                .id()
                .and_then(|id| i32::try_from(id).ok())
                .filter(|id| *id > 0)
                .ok_or_else(|| io::Error::other("Missing subprocess group ID"))?;
            Ok(Self(group))
        }
    }

    impl Drop for ProcessTree {
        fn drop(&mut self) {
            // SAFETY: prepare() places the subprocess in its own process group.
            unsafe {
                libc::kill(-self.0, libc::SIGKILL);
            }
        }
    }

    pub(super) fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
        let source = CString::new(source.as_os_str().as_bytes())?;
        let destination = CString::new(destination.as_os_str().as_bytes())?;
        // SAFETY: both paths are live, NUL-terminated strings. NOREPLACE and EXCL fail
        // if the destination appeared after it was checked in McpWiz.
        #[cfg(target_os = "linux")]
        let status = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                source.as_ptr(),
                libc::AT_FDCWD,
                destination.as_ptr(),
                libc::RENAME_NOREPLACE,
            ) as libc::c_int
        };
        #[cfg(target_os = "macos")]
        let status =
            unsafe { libc::renamex_np(source.as_ptr(), destination.as_ptr(), libc::RENAME_EXCL) };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Atomic publication is unavailable on this platform",
        ));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::{
        env, mem,
        os::windows::{
            ffi::OsStrExt,
            fs::MetadataExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileExW},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{
                CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
            },
        },
    };

    pub(super) fn windows_path_part(part: &OsStr) -> bool {
        let Some(part) = part.to_str() else {
            return false;
        };
        if part.ends_with([' ', '.']) || part.contains([':', '<', '>', '"', '|', '?', '*']) {
            return false;
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        ) {
            return false;
        }
        for prefix in ["COM", "LPT"] {
            if stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            }) {
                return false;
            }
        }
        true
    }

    pub(super) fn is_reparse(metadata: &Metadata) -> bool {
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }

    pub(super) fn same_volume(_: &Metadata, _: &Metadata) -> bool {
        // Windows volume mount points are reparse points, checked separately.
        true
    }

    pub(super) fn native_extension(path: &Path) -> bool {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    }

    pub(super) fn can_execute(_: &Metadata) -> bool {
        true
    }

    pub(super) fn prepare(command: &mut Command, scratch: &Path) {
        command
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .env("TEMP", scratch)
            .env("TMP", scratch);
        for name in ["SystemRoot", "WINDIR"] {
            if let Some(value) = env::var_os(name) {
                command.env(name, value);
            }
        }
    }

    pub(crate) struct ProcessTree {
        _job: OwnedHandle,
    }

    impl ProcessTree {
        pub(crate) fn attach(child: &Child) -> io::Result<Self> {
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("Missing subprocess handle"))?;
            let pid = child
                .id()
                .ok_or_else(|| io::Error::other("Missing subprocess ID"))?;

            // SAFETY: default job security, no job name. The successful result is owned.
            let job = own_handle(unsafe { CreateJobObjectW(ptr::null(), ptr::null()) })?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the job and process are live, and the limits buffer matches the class.
            let configured = unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    ptr::from_ref(&limits).cast(),
                    mem::size_of_val(&limits) as u32,
                ) != 0
                    && AssignProcessToJobObject(job.as_raw_handle(), process) != 0
            };
            if !configured {
                return Err(io::Error::last_os_error());
            }
            // A just-created suspended process has a single thread. Attaching the
            // job before resuming it also contains children launched by installer shims.
            let thread = initial_thread(pid)?;
            // SAFETY: initial_thread() opened this live thread with THREAD_SUSPEND_RESUME.
            if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { _job: job })
        }
    }

    fn initial_thread(pid: u32) -> io::Result<OwnedHandle> {
        // SAFETY: an all-process thread snapshot does not take pointer arguments.
        let snapshot = own_handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry = THREADENTRY32 {
            dwSize: mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        // SAFETY: the snapshot is live and entry is a correctly sized buffer.
        let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: this is a thread ID from the OS snapshot.
                return own_handle(unsafe {
                    OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID)
                });
            }
            entry.dwSize = mem::size_of::<THREADENTRY32>() as u32;
            // SAFETY: same live snapshot and buffer as above.
            found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
        }
        Err(io::Error::other(
            "Cannot find the suspended subprocess thread",
        ))
    }

    fn own_handle(handle: HANDLE) -> io::Result<OwnedHandle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: caller provides a successful, newly allocated Windows handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    pub(super) fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
        let source: Vec<u16> = source.as_os_str().encode_wide().chain([0]).collect();
        let destination: Vec<u16> = destination.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: both paths are live, NUL-terminated UTF-16. Setting no flags
        // disables overwrite and cross-volume copy.
        if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub(crate) use imp::ProcessTree;

pub(super) fn normal_path_part(part: &OsStr) -> bool {
    imp::windows_path_part(part)
}

pub(super) fn is_reparse(metadata: &Metadata) -> bool {
    imp::is_reparse(metadata)
}

pub(super) fn same_volume(parent: &Metadata, child: &Metadata) -> bool {
    imp::same_volume(parent, child)
}

pub(super) fn native_extension(path: &Path) -> bool {
    imp::native_extension(path)
}

pub(super) fn can_execute(metadata: &Metadata) -> bool {
    imp::can_execute(metadata)
}

pub(super) fn prepare(command: &mut Command, scratch: &Path) {
    imp::prepare(command, scratch);
}

pub(crate) fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
    imp::rename_no_replace(source, destination)
        .or_else(|error| link_instead(error, source, destination))
}

/// Some filesystems (NFS, CIFS, FUSE, older ZFS) cannot rename without replacing.
/// A hard link also refuses an existing target, but only works for files.
pub(super) fn link_instead(error: io::Error, source: &Path, destination: &Path) -> io::Result<()> {
    let unsupported = matches!(
        error.kind(),
        io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
    );
    // macOS answers with this one. Rust 1.92 has no error kind for it there.
    #[cfg(unix)]
    let unsupported = unsupported || error.raw_os_error() == Some(libc::ENOTSUP);
    if !unsupported || !source.is_file() {
        return Err(error);
    }
    fs::hard_link(source, destination)?;
    // This name is in the staging folder, which is removed anyway.
    let _ = fs::remove_file(source);
    Ok(())
}
