//! Sends one OS notification, on its own thread. A failure is warned once and
//! never fatal.

use std::sync::atomic::{AtomicBool, Ordering};

use skein_tray::notices::Notice;
use tao::event_loop::EventLoopProxy;

use super::UserEvent;

static WARNED: AtomicBool = AtomicBool::new(false);

/// Which profile the notification comes from: Windows names it by the
/// identifier (the app's `AppUserModelId`), Linux by the label.
#[derive(Debug, Clone)]
pub struct Sender {
    #[cfg(windows)]
    identifier: String,
    #[cfg(all(unix, not(target_os = "macos")))]
    label: String,
}

impl Sender {
    #[allow(unused_variables)] // each OS keeps only what it uses
    pub fn new(identifier: &str, label: &str) -> Self {
        Self {
            #[cfg(windows)]
            identifier: identifier.to_owned(),
            #[cfg(all(unix, not(target_os = "macos")))]
            label: label.to_owned(),
        }
    }
}

/// Shows `notice` without blocking the caller. On Windows a click opens Skein.
pub fn send(notice: Notice, from: Sender, proxy: EventLoopProxy<UserEvent>) {
    let spawned = std::thread::Builder::new()
        .name("skein-tray-notify".into())
        .spawn(move || {
            if let Err(e) = show(&notice, &from, proxy) {
                failed(&e);
            }
        });
    if let Err(e) = spawned {
        failed(&format!("cannot start the thread: {e}"));
    }
}

fn failed(error: &str) {
    if WARNED.swap(true, Ordering::Relaxed) {
        tracing::debug!("cannot send a notification: {error}");
    } else {
        tracing::warn!("cannot send a notification: {error}");
    }
}

#[cfg(windows)]
fn show(notice: &Notice, from: &Sender, proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
    use skein_tray::menu::Action;

    // The app registers the id; without it Windows drops the toast silently.
    if !skein_winnotify::is_app_registered(&from.identifier) {
        failed(&format!(
            "{} is not registered; start Skein once",
            from.identifier
        ));
    }
    skein_winnotify::show_toast(
        &from.identifier,
        None,
        &notice.title,
        &notice.body,
        move |_| {
            let open = Action::OpenSkein.as_id().to_owned();
            let _ = proxy.send_event(UserEvent::Menu(open));
        },
    )
    .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn show(notice: &Notice, _from: &Sender, _proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
    use std::process::{Command, Stdio};

    // Title and body go in argv, never into the script text: the body holds a
    // name chosen on another device.
    let status = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
            "-e",
            "end run",
        ])
        .args([&notice.title, &notice.body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("osascript ended with {status}"))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn show(notice: &Notice, from: &Sender, _proxy: EventLoopProxy<UserEvent>) -> Result<(), String> {
    // A server with `body-markup` reads the body as markup, and it holds a
    // name chosen on another device.
    let markup =
        notify_rust::get_capabilities().is_ok_and(|all| all.iter().any(|c| c == "body-markup"));
    let body = if markup {
        notice
            .body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    } else {
        notice.body.clone()
    };
    notify_rust::Notification::new()
        .appname(&from.label)
        .summary(&notice.title)
        .body(&body)
        .show()
        .map(drop)
        .map_err(|e| e.to_string())
}
