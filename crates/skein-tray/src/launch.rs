//! How "Open Skein" starts the app (#918): the exact app that started the
//! tray, never whatever the OS has registered for the URL scheme (with several
//! copies sharing a bundle identifier, macOS picked an older one).
//!
//! [`plan`] and [`command`] are pure; [`spawn`] is the one impure step.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What to start.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    /// A macOS bundle: a URL in argv is ignored there, links arrive as Apple
    /// events, so `open -a <bundle> <url>` delivers it to this very bundle.
    MacBundle { bundle: PathBuf, url: String },
    /// The executable itself, with the URL as its one argument: the deep-link
    /// and single-instance plugins read argv.
    Exe { exe: PathBuf, url: String },
}

/// The `<X>.app` of an `<X>.app/Contents/MacOS/<file>` path.
fn bundle_of(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then_some(bundle)
}

/// Picks the launch for `app_exe` and the link `url`.
#[must_use]
pub fn plan(app_exe: &Path, url: &str, macos: bool) -> Launch {
    match bundle_of(app_exe).filter(|_| macos) {
        Some(bundle) => Launch::MacBundle {
            bundle: bundle.to_path_buf(),
            url: url.to_owned(),
        },
        None => Launch::Exe {
            exe: app_exe.to_path_buf(),
            url: url.to_owned(),
        },
    }
}

/// The program and arguments that carry out `launch`.
#[must_use]
pub fn command(launch: &Launch) -> (PathBuf, Vec<OsString>) {
    match launch {
        Launch::MacBundle { bundle, url } => (
            PathBuf::from("/usr/bin/open"),
            vec!["-a".into(), bundle.into(), url.into()],
        ),
        Launch::Exe { exe, url } => (exe.clone(), vec![url.into()]),
    }
}

/// Starts `launch` without waiting for it. Stdio is null.
///
/// # Errors
/// The program could not be spawned.
pub fn spawn(launch: &Launch) -> std::io::Result<()> {
    let (program, args) = command(launch);
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn()?;
    reap(child);
    Ok(())
}

/// Unix: an exited child stays a zombie until waited on, so a short-lived
/// thread waits for it (the app itself usually outlives the click, as does a
/// finished `open`). Windows has no zombies; dropping the handle suffices.
#[cfg(unix)]
fn reap(mut child: std::process::Child) {
    if let Err(e) = std::thread::Builder::new()
        .name("skein-tray-reaper".to_owned())
        .spawn(move || {
            let _ = child.wait();
        })
    {
        tracing::warn!(
            "cannot start the reaper thread, the launched app stays a zombie until the tray exits: {e}"
        );
    }
}

#[cfg(not(unix))]
fn reap(child: std::process::Child) {
    drop(child);
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "skein-local://open";

    fn exe(path: &str, macos: bool) -> Launch {
        plan(Path::new(path), URL, macos)
    }

    fn bundle(path: &str) -> Launch {
        Launch::MacBundle {
            bundle: path.into(),
            url: URL.into(),
        }
    }

    fn plain(path: &str) -> Launch {
        Launch::Exe {
            exe: path.into(),
            url: URL.into(),
        }
    }

    #[test]
    fn a_mac_bundle_exe_plans_the_bundle() {
        assert_eq!(
            exe(
                "/Applications/Skein (local).app/Contents/MacOS/skein-app-local",
                true
            ),
            bundle("/Applications/Skein (local).app")
        );
        assert_eq!(
            exe("/Applications/Skein.app/Contents/MacOS/skein-app", true),
            bundle("/Applications/Skein.app")
        );
    }

    #[test]
    fn anything_else_plans_the_exe() {
        for (path, macos) in [
            ("/repo/target/debug/skein-app", true),
            ("/Users/x/Skein.app/skein-app", true),
            ("/Users/x/Skein.app/Contents/Helpers/skein-app", true),
            ("/Users/x/Skein.app/Contents/MacOS/sub/skein-app", true),
            ("/Users/x/Foo.app/bar/Contents/MacOS/skein-app", true),
            ("/Users/x/app/Contents/MacOS/skein-app", true),
            ("/Applications/Skein.app/Contents/MacOS/skein-app", false),
            ("C:\\Program Files\\Skein\\skein-app.exe", false),
            ("/usr/bin/skein-app", false),
        ] {
            assert_eq!(exe(path, macos), plain(path), "{path}");
        }
    }

    #[test]
    fn command_for_a_bundle_goes_through_open_a() {
        let (program, args) = command(&bundle("/Applications/Skein (local).app"));
        assert_eq!(program, PathBuf::from("/usr/bin/open"));
        assert_eq!(
            args,
            vec![
                OsString::from("-a"),
                OsString::from("/Applications/Skein (local).app"),
                OsString::from(URL)
            ]
        );
    }

    #[test]
    fn command_for_an_exe_runs_it_with_the_url() {
        let (program, args) = command(&plain("C:\\Skein\\skein-app.exe"));
        assert_eq!(program, PathBuf::from("C:\\Skein\\skein-app.exe"));
        assert_eq!(args, vec![OsString::from(URL)]);
    }
}
