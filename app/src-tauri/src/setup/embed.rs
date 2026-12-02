//! Embeds the daemon: builds the Tauri side of the in-process transport,
//! calls `Daemon::build`, hands every piece to `app.manage` and spawns the
//! two listener tasks. The construction itself is Tauri-free
//! (`skein-daemon`'s `daemon.rs`).

use std::sync::Arc;

use skein_daemon::daemon::{self, Daemon, Probe};
use skein_daemon::dispatch::Dispatcher;
use skein_daemon::transport::{DaemonLink, InProcessLink, InProcessTransport};
use tauri::Manager;

use crate::paths::Paths;
use crate::tauri_client::{TauriClientRequests, TauriWebviewCapture};
use crate::tauri_event_sink::TauriEventSink;

/// Resolves the paths, creates the app data dir, loads the spawn settings,
/// starts the login-shell probe and manages `SpawnEnvState`.
pub(super) fn spawn_env(app: &mut tauri::App) -> Result<Paths, Box<dyn std::error::Error>> {
    let paths = crate::tauri_paths::from_app(app)?;
    app.manage(Arc::new(daemon::spawn_env(&paths, Probe::Start)?));
    Ok(paths)
}

/// Builds the daemon over the Tauri transport, manages its pieces and
/// spawns its listeners. The database is managed last.
pub(super) fn daemon(
    app: &mut tauri::App,
    paths: &Paths,
) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let transport = InProcessTransport {
        events: Arc::new(TauriEventSink::new(handle.clone())),
        client: Arc::new(TauriClientRequests::new(handle.clone())),
        capture: Arc::new(TauriWebviewCapture::new(handle)),
    };
    let spawn_env = Arc::clone(&*app.state::<Arc<crate::SpawnEnvState>>());
    // Each build profile configures exactly one deep-link scheme (#812).
    let link_scheme = crate::open_request::configured_schemes(app.config())
        .into_iter()
        .next();
    // #846: setup runs on no runtime; the daemon's worker threads enter Tauri's.
    let tauri::async_runtime::RuntimeHandle::Tokio(runtime) = tauri::async_runtime::handle();
    let d = Daemon::build(
        paths,
        spawn_env,
        app.config().identifier.clone(),
        link_scheme,
        transport,
        runtime,
    )?;

    let start_rooms = d.rooms_starter();
    // #794: client commands reach the daemon through this link.
    let link: Arc<dyn DaemonLink> =
        Arc::new(InProcessLink::new(Arc::new(Dispatcher::from_daemon(&d))));
    app.manage(link);
    app.manage(d.harness_config);
    app.manage(d.rooms);
    app.manage(d.boot_resume);
    app.manage(d.harness_runner);
    app.manage(d.pty);
    app.manage(d.phase);
    app.manage(d.delivery);
    // #698: the Windows updater exits without RunEvent::Exit; this guard's
    // Drop (via cleanup_before_exit) stops the sidecars on that path.
    app.resources_table()
        .add(crate::opencode_sidecar::SidecarExitGuard::new(
            d.sidecars.clone(),
        ));
    app.manage(d.sidecars);
    app.manage(d.watcher);
    app.manage(d.claude);
    app.manage(d.opencode);
    app.manage(d.hermes_actions);
    app.manage(d.events);
    app.manage(d.event_seq);

    // Managed so `agent_request_complete` (#328) can reach the same
    // pending-request map the HTTP server's handlers register requests on.
    if let Some(api) = d.agent_api {
        app.manage(api);
    }
    if let Some(server) = d.agent_api_server {
        tauri::async_runtime::spawn(server);
    }
    app.manage(d.agent_endpoint);

    if let Some(server) = d.preview_server {
        tauri::async_runtime::spawn(server);
    }
    app.manage(d.preview);
    app.manage(d.preview_endpoint);

    app.manage(d.db);

    // #759: launching continues where it left off. Load and prepare the rooms
    // and let the daemon start every open room's harnesses without waiting for
    // a view. Off the setup thread (the load probes sessions); a failure is
    // not fatal, the webview's own load and retry card still apply.
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = start_rooms() {
            tracing::warn!(error = %e, "daemon start: loading the rooms failed");
        }
    });
    Ok(())
}
