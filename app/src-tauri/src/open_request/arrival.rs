//! Arrival: how a request reaches the slot and pokes the frontend.

use std::path::Path;

use tauri::{AppHandle, Emitter, Url};
use tauri_plugin_deep_link::DeepLinkExt;

use super::OPEN_REQUEST_EVENT;
use super::argv::path_from_args;
use super::link::{LinkAction, configured_schemes, link_action};
use super::slot::{Pending, set_pending, set_pending_room};

/// Raise the window and, with a request, queue it and poke the frontend.
pub(super) fn deliver(app: &AppHandle, pending: Option<Pending>) {
    crate::setup::raise_main_window(app);
    if let Some(pending) = pending {
        match pending {
            Pending::Path(path) => set_pending(path),
            Pending::Room {
                room_id,
                harness_id,
                daemon_id,
            } => set_pending_room(room_id, harness_id, daemon_id),
        }
        if let Err(e) = app.emit(OPEN_REQUEST_EVENT, ()) {
            tracing::warn!(error = %e, "open request: poke failed");
        }
    }
}

pub(super) fn deliver_link(app: &AppHandle, url: &Url, schemes: &[String]) {
    match link_action(url, schemes) {
        Some(LinkAction::Focus) => deliver(app, None),
        Some(LinkAction::Open(path)) => deliver(app, Some(Pending::Path(path))),
        Some(LinkAction::Room {
            room_id,
            harness_id,
            daemon_id,
        }) => deliver(
            app,
            Some(Pending::Room {
                room_id,
                harness_id,
                daemon_id,
            }),
        ),
        None => tracing::warn!(%url, "open request: ignoring a link Skein does not handle"),
    }
}

/// The single-instance callback: a second launch, already exited,
/// forwarded its argv (argv[0] included) and working directory here.
/// A link launch on Windows/Linux arrives this way too; the deep-link
/// plugin routes that one to [`init`]'s listener, so here it only
/// raises the window.
///
/// The forward itself cannot split a path containing its own delimiter
/// (#393): `tauri-plugin-single-instance` 2.4.5 joins argv with `|` only
/// on Windows, where `|` is illegal in a file name anyway; macOS forwards
/// argv joined with `\0`; Linux forwards it as a genuine string list over
/// `DBus`, never joined at all.
pub(crate) fn from_second_instance(app: &AppHandle, argv: &[String], cwd: &str) {
    let after_exe = argv.get(1..).unwrap_or_default();
    deliver(
        app,
        path_from_args(after_exe, Path::new(cwd)).map(Pending::Path),
    );
}

/// Pick up whatever this process itself was launched with, and listen
/// for links from now on. Called from `setup()`.
pub(crate) fn init(app: &tauri::App) {
    // A path on our own command line. No poke: nothing is listening
    // yet, and the post-hydrate drain is exactly what picks it up.
    let own_args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap_or_default();
    if let Some(path) = path_from_args(&own_args, &cwd) {
        set_pending(path);
    }

    let schemes = configured_schemes(app.config());
    let handle = app.handle().clone();
    let link_schemes = schemes.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            deliver_link(&handle, &url, &link_schemes);
        }
    });
    // A cold launch *by* a link on Windows/Linux: the plugin read argv
    // during its own setup, before the listener above existed. (macOS
    // delivers a cold-launch link as a later `Opened` event instead,
    // which the listener catches.)
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        for url in urls {
            deliver_link(app.handle(), &url, &schemes);
        }
    }
    // An installed build's scheme is registered by its installer. A
    // dev build never runs one, so register it here — Windows and
    // Linux only; macOS reads the scheme from the bundle's Info.plist.
    #[cfg(all(debug_assertions, any(windows, target_os = "linux")))]
    if let Err(e) = app.deep_link().register_all() {
        tracing::warn!(error = %e, "open request: registering the dev link scheme failed");
    }
}
