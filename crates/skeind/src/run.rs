//! Builds the daemon without Tauri, serves it on the local socket and runs
//! it until it is asked to stop (#798), mirroring
//! `app/src-tauri/src/setup/embed.rs` step for step.
//!
//! Order: instance lock, logging, OS signal handlers, socket claim, build,
//! listen for stop requests, serve, start the rooms, wait for an OS signal or
//! a stop request, then the shutdown in [`crate::shutdown`].

use std::sync::Arc;

use skein_daemon::accept::{StartListen, net, platform};
use skein_daemon::build_info;
use skein_daemon::daemon::{Daemon, Probe, spawn_env};
use skein_daemon::dispatch::Dispatcher;
use skein_daemon::paths::Paths;
use skein_daemon::transport::{
    DaemonLink, HelloInfo, InProcessLink, InProcessTransport, SocketServer,
};
use skein_daemon::workspaces::Workspaces;
use skein_proto::wire::Endpoint;

use crate::args::Args;
use crate::seams::{DroppedEvents, NoCapture, NoClient};
use crate::shutdown::{self, Stop};

/// Runs the daemon until an OS signal or a stop request, then shuts it down
/// cleanly; `Ok` is exit code 0.
///
/// # Errors
/// Anything that stops it starting: the data dir lock (another daemon owns
/// it), the database, the socket, the signal handler.
pub async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    build_info::set_version(crate::build::VERSION);
    build_info::set_commit(crate::build::commit());
    skein_daemon::tls::install_rustls_provider();

    // Own the data dir first (#798): nothing may open `skein.db` before this
    // succeeds. Held until `run` returns, after the exit flush. A daemon that
    // is still stopping is waited for (#1090).
    let (_instance_lock, lock_waited) =
        crate::lock_wait::acquire(&args.identifier, &args.data_dir).await?;

    // A configured workspace root that is not a folder is a refusal to start
    // (#981), checked before anything is opened or claimed.
    let workspaces = match &args.workspace_root {
        Some(root) => Workspaces::configure(root)?,
        None => Workspaces::none(),
    };

    // Logging only now: a refused second daemon never opens the running
    // daemon's log. Declared after the lock so it drops first, flushing the
    // last lines while the data dir is still owned.
    let _log_guard = crate::logging::init(&args.log_dir)?;
    tracing::info!(
        version = build_info::version(),
        pid = std::process::id(),
        identifier = %args.identifier,
        data_dir = %args.data_dir.display(),
        log_dir = %args.log_dir.display(),
        workspace_root = ?workspaces.root(),
        link_scheme = ?args.link_scheme,
        endpoint = %Endpoint::for_profile(&args.identifier, &args.data_dir),
        "skeind starting"
    );
    if let Some(waited) = lock_waited {
        tracing::info!(
            waited_ms = u64::try_from(waited.as_millis()).unwrap_or(u64::MAX),
            "waited for the previous daemon to release the data dir lock"
        );
    }

    // Before anything slow: a signal during startup is queued, seen at the
    // final wait and handled by the normal clean shutdown.
    let mut signals = crate::signals::StopSignals::new()?;

    // Claim the endpoint next: `Daemon::build` opens the
    // database, revokes every agent token and sweeps sidecars, which must not
    // happen to a daemon that is already running on this profile. A client
    // that connects before `attach` just waits for its hello reply.
    let endpoint = Endpoint::for_profile(&args.identifier, &args.data_dir);
    let claimed = SocketServer::claim(&endpoint)?;

    // The network listener (#978), only when asked for: bound and keyed
    // before the daemon is built, so a busy port or a bad key stops the start.
    // A data folder that forbids listening (#1209) gets neither.
    let net = match args.listen {
        Some(addr) => match platform::listen_refusal(&args.data_dir) {
            Some(code) => StartListen::Refused { addr, code },
            None => StartListen::Prepared(net::prepare(addr, &args.data_dir).await?),
        },
        None => StartListen::Setting,
    };

    let paths = Paths {
        data_dir: args.data_dir.clone(),
        resource_dir: Ok(args.resource_dir.clone()),
    };
    let spawn_env = Arc::new(spawn_env(&paths, Probe::Start)?);
    let transport = InProcessTransport {
        events: Arc::new(DroppedEvents),
        client: Arc::new(NoClient),
        capture: Arc::new(NoCapture),
    };
    let mut d = Daemon::build(
        &paths,
        spawn_env,
        args.identifier.clone(),
        args.link_scheme.clone(),
        transport,
        tokio::runtime::Handle::current(),
    )?
    .with_workspaces(workspaces);

    // Before anything serves: a stop request must never be refused.
    let mut stop_requests = d.lifecycle.listen();

    let link: Arc<dyn DaemonLink> =
        Arc::new(InProcessLink::new(Arc::new(Dispatcher::from_daemon(&d))));
    let info = || HelloInfo {
        build: build_info::version().to_string(),
        daemon_id: d.identity.daemon_id.clone(),
        host_name: d.identity.host_name.clone(),
    };
    // #978, #1208: `--listen`'s listener when given, else what the accept
    // setting says. Before the socket serves; never waits for a bind.
    d.accept.start(Arc::clone(&link), info(), net);
    let server = claimed
        .attach(Arc::clone(&link), info(), Arc::clone(&d.event_seq))
        .with_clients(Arc::clone(&d.clients));

    if let Some(s) = d.agent_api_server.take() {
        tokio::spawn(s);
    }
    if let Some(s) = d.preview_server.take() {
        tokio::spawn(s);
    }
    let (close_socket, socket_closing) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(server.serve_until(async {
        let _ = socket_closing.await;
    }));

    // #1109: dial the stored peer links, with or without a listener or an
    // app. What a peer asks over one goes through the same link as the
    // socket's requests. `Daemon::shutdown` ends them.
    d.peer_links.start(link);

    let start_rooms = d.rooms_starter();
    // #343: only here, never from the daemon itself, so no test reads the
    // real `~/.claude`.
    let usage_rebuild = Arc::clone(&d.usage_rebuild);
    tokio::task::spawn_blocking(move || match start_rooms() {
        Ok(()) => usage_rebuild.spawn_once(),
        Err(e) => tracing::error!(error = %e, "loading the rooms failed"),
    });

    tracing::info!(%endpoint, "skeind listening");
    let reason = tokio::select! {
        reason = signals.recv() => reason.to_owned(),
        reason = stop_requests.requested() => reason,
    };
    // `signals` stays alive to the end of `run`, so a second signal during
    // the shutdown is swallowed, not handed to the default action.
    shutdown::run(Stop { reason }, d, close_socket, serving).await
}
