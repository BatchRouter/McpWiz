use std::{io::Write, thread};

use super::*;

#[test]
fn renamed_backends_discover_the_short_command_and_keep_the_long_fallback() {
    let bin = tempfile::tempdir().unwrap();
    let path = env::join_paths([bin.path()]).unwrap();
    let native = |name| {
        bin.path()
            .join(format!("{name}{}", env::consts::EXE_SUFFIX))
    };
    for (backend, short, long) in [
        (Backend::Grep, "gwz", "grepwiz"),
        (Backend::Hash, "hwz", "hashwiz"),
        (Backend::Watch, "wwz", "watchwiz"),
        (Backend::Bench, "bwiz", "benchwiz"),
        (Backend::Api, "awz", "apiwiz"),
        (Backend::Disk, "dwz", "diskwiz"),
    ] {
        let old = native(long);
        let new = native(short);
        let fixture = env::current_exe().unwrap();
        fs::hard_link(&fixture, &old)
            .or_else(|_| fs::copy(&fixture, &old).map(|_| ()))
            .unwrap();
        let fallback = Executables::with_path(Backends::default(), &path).unwrap();
        assert_eq!(
            fallback.get(backend),
            Some(old.canonicalize().unwrap().as_path())
        );
        fs::hard_link(&old, &new).unwrap();
        let preferred = Executables::with_path(Backends::default(), &path).unwrap();
        assert_eq!(
            preferred.get(backend),
            Some(new.canonicalize().unwrap().as_path())
        );
    }
}

fn runtime(root: &Path) -> Runtime {
    Runtime::new(root, true, Backends::default(), Duration::from_secs(3), 2).unwrap()
}

#[test]
fn paths_stay_under_the_selected_root_and_output_must_be_new() {
    let workspace = tempfile::tempdir().unwrap();
    let runtime = runtime(workspace.path());
    fs::create_dir(workspace.path().join("folder")).unwrap();
    fs::write(workspace.path().join("folder/original.txt"), b"original").unwrap();

    assert_eq!(runtime.read_path(".").unwrap(), runtime.root());
    assert!(runtime.read_path("folder/original.txt").is_ok());
    assert!(runtime.read_path("../").is_err());
    assert!(runtime.read_path("folder/../folder").is_err());
    assert!(
        runtime
            .read_path(workspace.path().to_str().unwrap())
            .is_err()
    );
    assert!(runtime.new_path("folder/original.txt").is_err());
    assert!(runtime.new_path("missing/output.txt").is_err());
    assert!(runtime.new_path("folder/output.txt").is_ok());
    #[cfg(windows)]
    for path in [
        "C:folder",
        "folder/NUL.txt",
        "folder/file:stream",
        "folder/output.",
        "folder/output ",
    ] {
        assert!(runtime.new_path(path).is_err(), "{path}");
    }

    let replacement = runtime.new_path("folder/output.txt").unwrap();
    let existing = runtime.read_path("folder/original.txt").unwrap();
    fs::write(&replacement, b"staged").unwrap();
    assert!(platform::rename_no_replace(&replacement, &existing).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"original");

    let source = runtime.new_path("staged-folder").unwrap();
    let destination = runtime.new_path("published-folder").unwrap();
    fs::create_dir(&source).unwrap();
    fs::create_dir(&destination).unwrap();
    assert!(platform::rename_no_replace(&source, &destination).is_err());
    fs::remove_dir(&destination).unwrap();
    runtime.publish_new(&source, &destination).unwrap();
    assert!(destination.is_dir());
    assert!(!source.exists());
}

#[test]
fn a_file_is_linked_where_rename_without_replace_is_unsupported() {
    let folder = tempfile::tempdir().unwrap();
    let (source, destination) = (folder.path().join("staged"), folder.path().join("new"));
    #[cfg(not(unix))]
    let unsupported = || io::Error::from(io::ErrorKind::InvalidInput);
    #[cfg(unix)]
    let unsupported = || io::Error::from_raw_os_error(libc::ENOTSUP);
    fs::write(&source, b"staged").unwrap();
    fs::write(&destination, b"original").unwrap();
    assert!(platform::link_instead(unsupported(), &source, &destination).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"original");

    fs::remove_file(&destination).unwrap();
    platform::link_instead(unsupported(), &source, &destination).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"staged");
    assert!(!source.exists());
}

#[test]
fn tree_limit_allows_the_exact_bound_and_checks_cancellation() {
    let workspace = tempfile::tempdir().unwrap();
    let runtime = runtime(workspace.path());
    fs::create_dir(workspace.path().join("folder")).unwrap();
    fs::write(workspace.path().join("folder/file.txt"), b"fixture").unwrap();
    let cancel = CancellationToken::new();
    assert!(runtime.read_tree(".", &cancel).is_ok());
    fs::write(workspace.path().join("extra.txt"), b"fixture").unwrap();
    assert!(
        runtime
            .read_tree(".", &cancel)
            .unwrap_err()
            .contains("entry limit")
    );
    cancel.cancel();
    assert!(
        runtime
            .read_tree(".", &cancel)
            .unwrap_err()
            .contains("cancelled")
    );
}

#[cfg(unix)]
#[test]
fn workspace_links_and_root_replacement_are_rejected() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    let outside = temp.path().join("outside");
    fs::create_dir(&workspace).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("fixture.txt"), b"outside root").unwrap();
    let runtime = runtime(&workspace);
    symlink(&outside, workspace.join("escape")).unwrap();
    assert!(runtime.read_path("escape/fixture.txt").is_err());
    assert!(runtime.new_path("escape/output.txt").is_err());
    assert!(runtime.read_tree(".", &CancellationToken::new()).is_err());

    fs::rename(&workspace, temp.path().join("old")).unwrap();
    fs::create_dir(&workspace).unwrap();
    assert!(runtime.read_path(".").unwrap_err().contains("replaced"));
}

#[tokio::test]
async fn native_subprocess_output_timeout_and_cancellation_are_bounded() {
    let workspace = tempfile::tempdir().unwrap();
    let runtime = Runtime::new(
        workspace.path(),
        false,
        Backends {
            copywiz: Some(env::current_exe().unwrap()),
            ..Backends::default()
        },
        Duration::from_secs(1),
        2,
    )
    .unwrap();
    let run = |mode: &str, cancel| {
        let args: Vec<OsString> = [
            "--exact",
            "runtime::tests::native_fixture",
            "--nocapture",
            "--skip",
            mode,
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let runtime = runtime.clone();
        async move { runtime.run(Backend::Copy, &args, cancel).await }
    };

    let ok = run("mcpwiz-fixture-ok", CancellationToken::new())
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&ok.stdout).contains("fixture-ran"));
    let output = run("mcpwiz-fixture-output", CancellationToken::new()).await;
    assert!(output.err().unwrap().contains("2 MiB limit"));
    let slow = run("mcpwiz-fixture-slow", CancellationToken::new()).await;
    assert!(slow.err().unwrap().contains("timeout"));

    let cancel = CancellationToken::new();
    let pending = run("mcpwiz-fixture-slow", cancel.clone());
    let (result, ()) = tokio::join!(pending, async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.cancel();
    });
    assert!(result.err().unwrap().contains("cancelled"));
}

#[test]
fn native_fixture() {
    for argument in env::args() {
        match argument.as_str() {
            "mcpwiz-fixture-ok" => println!("fixture-ran"),
            "mcpwiz-fixture-output" => {
                std::io::stdout()
                    .write_all(&vec![b'a'; MAX_OUTPUT + 1])
                    .unwrap();
            }
            "mcpwiz-fixture-slow" => thread::sleep(Duration::from_secs(10)),
            _ => (),
        }
    }
}
