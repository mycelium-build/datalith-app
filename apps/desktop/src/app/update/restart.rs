use super::Staged;

pub(super) fn install(staged: Staged) {
    // GPUI polls quit futures after clearing windows.
    // Wait here because its shutdown timeout must not interrupt replacement of the application.
    let worker = std::thread::Builder::new()
        .name("datalith-update-install".into())
        .spawn(move || {
            #[cfg(unix)]
            let executable = std::env::var_os("APPIMAGE")
                .map(std::path::PathBuf::from)
                .map_or_else(std::env::current_exe, Ok);
            if let Err(error) = staged.update.install(&staged.bytes) {
                eprintln!("The update couldn't be installed: {error}");
                #[cfg(unix)]
                return;
            }
            #[cfg(unix)]
            if let Err(error) = executable.and_then(relaunch) {
                eprintln!("Couldn't restart Datalith: {error}");
            }
        });
    match worker {
        Ok(worker) => {
            if worker.join().is_err() {
                eprintln!("The update installer panicked");
            }
        }
        Err(error) => eprintln!("Couldn't start the update installer: {error}"),
    }
}

#[cfg(unix)]
fn relaunch(executable: std::path::PathBuf) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    let (script, target) = macos_app_bundle(&executable).map_or_else(
        || {
            (
                "while kill -0 \"$1\" 2>/dev/null; do sleep 1; done; exec \"$2\"",
                executable,
            )
        },
        |bundle| {
            (
                "while kill -0 \"$1\" 2>/dev/null; do sleep 1; done; open \"$2\"",
                bundle,
            )
        },
    );
    #[cfg(not(target_os = "macos"))]
    let (script, target) = (
        "while kill -0 \"$1\" 2>/dev/null; do sleep 1; done; exec \"$2\"",
        executable,
    );

    Command::new("/bin/sh")
        .args(["-c", script, "datalith-restart"])
        .arg(std::process::id().to_string())
        .arg(target)
        .env_remove("APPIMAGE")
        .env_remove("APPDIR")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
}

/// If `executable` lives at `<bundle>.app/Contents/MacOS/<bin>`, return `<bundle>.app`.
/// Reopening the bundle through `open` lets Launch Services resolve `CFBundleExecutable`.
#[cfg(any(target_os = "macos", test))]
fn macos_app_bundle(executable: &std::path::Path) -> Option<std::path::PathBuf> {
    let macos_dir = executable.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle = contents_dir.parent()?;
    (bundle.extension()?.to_str()? == "app").then(|| bundle.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::macos_app_bundle;
    use std::path::{Path, PathBuf};

    #[test]
    fn detects_enclosing_macos_app_bundle() {
        assert_eq!(
            macos_app_bundle(Path::new(
                "/Applications/Datalith.app/Contents/MacOS/datalith-app"
            )),
            Some(PathBuf::from("/Applications/Datalith.app"))
        );
        assert_eq!(
            macos_app_bundle(Path::new(
                "/Users/me/Applications/Datalith Preview.app/Contents/MacOS/datalith-preview-app"
            )),
            Some(PathBuf::from("/Users/me/Applications/Datalith Preview.app"))
        );
        assert_eq!(
            macos_app_bundle(Path::new("/usr/local/bin/datalith-app")),
            None
        );
    }
}
