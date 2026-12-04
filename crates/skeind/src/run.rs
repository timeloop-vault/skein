//! Builds the daemon without Tauri and serves it on the local socket,
//! mirroring `app/src-tauri/src/setup/embed.rs` step for step.

use std::sync::Arc;

use skein_daemon::build_info;
use skein_daemon::daemon::{Daemon, Probe, spawn_env};
use skein_daemon::dispatch::Dispatcher;
use skein_daemon::paths::Paths;
use skein_daemon::transport::{
    DaemonLink, HelloInfo, InProcessLink, InProcessTransport, SocketServer,
};
use skein_proto::wire::Endpoint;

use crate::args::Args;
use crate::seams::{DroppedEvents, NoCapture, NoClient};

/// Runs the daemon until Ctrl+C.
///
/// # Errors
/// Anything that stops it starting: the database, the socket (another daemon
/// owns it), the signal handler.
pub async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    build_info::set_version(env!("CARGO_PKG_VERSION"));
    skein_daemon::tls::install_rustls_provider();

    // Claim the endpoint before anything else: `Daemon::build` opens the
    // database, revokes every agent token and sweeps sidecars, which must not
    // happen to a daemon that is already running on this profile. A client
    // that connects before `attach` just waits for its hello reply.
    let endpoint = Endpoint::for_profile(&args.identifier, &args.data_dir);
    let claimed = SocketServer::claim(&endpoint)?;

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
        None,
        transport,
        tokio::runtime::Handle::current(),
    )?;

    let link: Arc<dyn DaemonLink> =
        Arc::new(InProcessLink::new(Arc::new(Dispatcher::from_daemon(&d))));
    let server = claimed.attach(
        link,
        HelloInfo {
            build: build_info::version().to_string(),
            instance_id: d.event_seq.instance_id().to_string(),
        },
    );

    if let Some(s) = d.agent_api_server.take() {
        tokio::spawn(s);
    }
    if let Some(s) = d.preview_server.take() {
        tokio::spawn(s);
    }
    tokio::spawn(server.serve());

    let start_rooms = d.rooms_starter();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = start_rooms() {
            eprintln!("skeind: loading the rooms failed: {e}");
        }
    });

    eprintln!(
        "skeind {} listening on {endpoint} (data dir {})",
        build_info::version(),
        args.data_dir.display()
    );
    tokio::signal::ctrl_c().await?;
    eprintln!("skeind: stopping");

    let rooms = Arc::clone(&d.rooms);
    match tokio::task::spawn_blocking(move || rooms.flush()).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => eprintln!("skeind: flushing the rooms failed: {e}"),
        Err(e) => eprintln!("skeind: flushing the rooms failed: {e}"),
    }
    Ok(())
}
