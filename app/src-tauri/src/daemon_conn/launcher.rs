//! The production seams: starting the real helpers and emitting to the
//! webview. [`for_app`] is the one constructor setup calls.

#![cfg_attr(
    test,
    expect(dead_code, reason = "tests build no Tauri app, so nothing here runs")
)]

use std::path::PathBuf;
use std::sync::Arc;

use skein_proto::wire::Endpoint;
use tauri::{AppHandle, Emitter};

use super::process::ProfileProcess;
use super::swap_link::SwapLink;
use super::{Config, DaemonKind, DaemonProcess, Launcher, Seams, Supervisor, Timings};
use crate::daemon_proc::{
    ChildWatch, ProfileInfo, SidecarNames, app_exe_dir, resolve_helper_path, resolve_path,
    spawn_detached, spawn_watched, tray_app_exe,
};
use crate::socket_calls::{SocketAgentCalls, serve_calls};
use crate::socket_link::page_streams::PageStreams;
use crate::tauri_client::{TauriClientRequests, TauriWebviewCapture};
use crate::tauri_event_sink::TauriEventSink;

/// The Tauri event every state change is emitted on.
const STATE_EVENT: &str = "skein://daemon-state";

/// Starts `skeind` and `skein-tray` from beside the app executable.
pub(super) struct ProcessLauncher {
    info: ProfileInfo,
    names: SidecarNames,
    exe_dir: PathBuf,
}

impl Launcher for ProcessLauncher {
    fn start_daemon(&self) -> Result<ChildWatch, String> {
        let path = resolve_path(&self.exe_dir, &self.names.daemon)?;
        let (pid, watch) = spawn_watched(&path, &self.info.daemon_args())
            .map_err(|e| format!("cannot start skeind ({}): {e}", path.display()))?;
        tracing::info!(pid, "started skeind");
        Ok(watch)
    }

    fn start_tray(&self) -> Result<(), String> {
        let app_exe = match std::env::current_exe() {
            // AppImage is Linux-only; a stray `APPIMAGE` elsewhere must not
            // replace the app's own executable (or macOS bundle).
            Ok(exe) => tray_app_exe(
                exe,
                std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")),
            ),
            Err(e) => {
                tracing::warn!("cannot find the app executable; not starting the tray helper: {e}");
                return Ok(());
            }
        };
        let Some(args) = self.info.tray_args(&app_exe) else {
            tracing::info!("no deep-link scheme in this build; not starting the tray helper");
            return Ok(());
        };
        let path = resolve_helper_path(&self.exe_dir, &self.names.tray, cfg!(target_os = "macos"))?;
        let pid = spawn_detached(&path, &args)
            .map_err(|e| format!("cannot start skein-tray ({}): {e}", path.display()))?;
        tracing::info!(pid, "started skein-tray");
        Ok(())
    }
}

/// Stands in for the real helpers when the app could not work out where they
/// are; the supervisor never calls it then.
struct NoLauncher(String);

impl Launcher for NoLauncher {
    fn start_daemon(&self) -> Result<ChildWatch, String> {
        Err(self.0.clone())
    }

    fn start_tray(&self) -> Result<(), String> {
        Err(self.0.clone())
    }
}

/// Stands in for ending a daemon by pid when the profile did not resolve.
struct NoProcess(String);

impl DaemonProcess for NoProcess {
    fn end_daemon(&self) -> Result<(), String> {
        Err(self.0.clone())
    }
}

/// What the profile gives the supervisor to work with.
fn profile(app: &AppHandle) -> Result<(ProcessLauncher, ProfileProcess, Endpoint), String> {
    let info = ProfileInfo::from_app(app)?;
    let external_bin = app.config().bundle.external_bin.clone().unwrap_or_default();
    let names = SidecarNames::resolve(&external_bin, cfg!(target_os = "macos"))?;
    let endpoint = Endpoint::for_profile(&info.identifier, &info.data_dir);
    let process = ProfileProcess::new(info.data_dir.clone(), &names.daemon);
    let launcher = ProcessLauncher {
        info,
        names,
        exe_dir: app_exe_dir()?,
    };
    Ok((launcher, process, endpoint))
}

/// The seams every supervisor shares: state events, the tagged event sink and
/// the daemon-to-client calls. Only the launcher and the process differ.
fn app_seams(
    app: &AppHandle,
    calls: SocketAgentCalls,
    launcher: Arc<dyn Launcher>,
    process: Arc<dyn DaemonProcess>,
) -> Seams {
    let tauri::async_runtime::RuntimeHandle::Tokio(serve_runtime) = tauri::async_runtime::handle();
    let requests = Arc::new(TauriClientRequests::new(app.clone()));
    let capture = Arc::new(TauriWebviewCapture::new(app.clone()));
    let emitter = app.clone();
    Seams {
        launcher,
        process,
        emit: Arc::new(move |state| {
            // Only spawns: this runs under the state lock.
            crate::hosts::app::on_state(&emitter, state);
            if let Err(e) = emitter.emit(STATE_EVENT, state) {
                tracing::warn!(error = %e, "daemon state not emitted");
            }
        }),
        events: Arc::new(TauriEventSink::new(app.clone())),
        serve_calls: Arc::new(move |daemon, receiver| {
            serve_runtime.spawn(serve_calls(
                daemon,
                receiver,
                Arc::clone(&requests),
                Arc::clone(&capture),
                calls.clone(),
            ));
        }),
    }
}

/// Never starts anything: a remote daemon is not the app's to launch or end.
struct NoRemoteControl;

impl Launcher for NoRemoteControl {
    fn start_daemon(&self) -> Result<ChildWatch, String> {
        Err("a remote daemon is not started from this app".to_owned())
    }

    fn start_tray(&self) -> Result<(), String> {
        Ok(())
    }
}

impl DaemonProcess for NoRemoteControl {
    fn end_daemon(&self) -> Result<(), String> {
        Err("a remote daemon is not ended from this app".to_owned())
    }
}

/// The seams of every remote daemon's supervisor (#987): the local ones minus
/// the launcher and the process, which refuse.
pub(crate) fn remote_seams(app: &AppHandle, calls: SocketAgentCalls) -> Seams {
    app_seams(
        app,
        calls,
        Arc::new(NoRemoteControl),
        Arc::new(NoRemoteControl),
    )
}

/// Builds the local daemon's supervisor over the real helpers, the Tauri
/// event sink, the webview seams and the profile's endpoint. Returns it with
/// the link to manage as the commands' `Link`. Connects nothing: call
/// `connect_or_start`. `page_streams` is the app's one registry, which every
/// supervisor of the set shares.
///
/// Never fails: when the profile cannot be resolved (a path, or
/// `bundle.externalBin` lacking `skeind` or `skein-tray`), the supervisor is
/// the [`Supervisor::unavailable`] one, whose state is `failed` with that
/// message and whose link answers "not connected".
pub(crate) fn for_app(
    app: &AppHandle,
    calls: SocketAgentCalls,
    page_streams: Arc<PageStreams>,
) -> (Supervisor, Arc<SwapLink>) {
    let (launcher, process, endpoint): (
        Arc<dyn Launcher>,
        Arc<dyn DaemonProcess>,
        Result<Endpoint, String>,
    ) = match profile(app) {
        Ok((launcher, process, endpoint)) => (Arc::new(launcher), Arc::new(process), Ok(endpoint)),
        Err(message) => (
            Arc::new(NoLauncher(message.clone())),
            Arc::new(NoProcess(message.clone())),
            Err(message),
        ),
    };
    // #846: the same runtime Tauri's commands run on.
    let tauri::async_runtime::RuntimeHandle::Tokio(runtime) = tauri::async_runtime::handle();
    let seams = app_seams(app, calls, launcher, process);
    match endpoint {
        Ok(endpoint) => {
            let config = Config {
                kind: DaemonKind::Local,
                endpoint,
                app_build: crate::build_info::VERSION.to_owned(),
                timings: Timings::default(),
            };
            Supervisor::new(config, runtime, seams, page_streams)
        }
        Err(message) => {
            tracing::error!(
                daemon = "unknown",
                local = true,
                %message,
                "cannot set up the connection to skeind"
            );
            Supervisor::unavailable(message, runtime, seams, page_streams)
        }
    }
}
