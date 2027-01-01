//! The request dispatcher (#794): the one place a client's [`Request`] is
//! turned into a call on the daemon's pieces. Every link (the in-process one,
//! the socket later) ends here, so there is one code path per command.
//!
//! Groups: rooms, git, fs, spawn env, resume, hermes profile, harness argv,
//! review surface, review, phase, delivery, runner, pty, harness events,
//! hermes actions, harness log, todos, agent API, design, daemon, plan usage,
//! structured, workspaces and devices.
//!
//! Adding a command group: a file in `skein-proto`'s `request/`, a module
//! here that takes the group's request enum and has a `yields` fn beside its
//! `dispatch` (#920), and one arm each in [`Dispatcher::dispatch`] and
//! [`Dispatcher::yields`].

use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use skein_proto::structured::StructuredStreamItem;
use skein_proto::{Request, RequestName, Response};

use crate::accept::AcceptService;
use crate::agent_api::AgentApiState;
use crate::agent_api::state::AgentApiEndpoint;
use crate::daemon::Daemon;
use crate::db::Database;
use crate::design::PreviewState;
use crate::design::entries::PreviewEndpoint;
use crate::event_seq::SeqEventSink;
use crate::event_sink::SharedEventSink;
use crate::harness_actions_hermes::HermesActionsManager;
use crate::harness_config::HarnessConfig;
use crate::harness_events_claude::{ClaudeEvent, ClaudeEventsManager};
use crate::harness_events_opencode::{OpencodeEvent, OpencodeEventsManager};
use crate::harness_phase::PhaseService;
use crate::harness_runner::HarnessRunner;
use crate::lifecycle::Lifecycle;
use crate::opencode_sidecar::OpencodeSidecarManager;
use crate::peer_link::PeerLinks;
use crate::prompt_delivery::DeliveryHandle;
use crate::pty::{PtyEvent, PtyManager};
use crate::room_store::RoomStore;
use crate::rooms_load::RoomsLoader;
use crate::spawn_env::state::SpawnEnvState;
use crate::stream_sink::StreamSink;
use crate::structured::permissions::StructuredPermissions;
use crate::structured::questions::StructuredQuestions;
use crate::watcher::WatcherManager;

mod accept;
mod agent_api;
mod context;
mod daemon;
mod delivery;
mod design;
mod design_fetch;
mod devices;
mod fs;
mod git;
mod harness_argv;
mod harness_events;
mod harness_log;
mod hermes_actions;
mod hermes_profile;
mod peer;
mod peer_scope;
mod peers;
mod phase;
mod plan_usage;
mod pty;
mod remote_scope;
mod resume;
mod review;
mod review_surface;
mod rooms;
mod runner;
mod spawn_env;
mod structured;
mod telemetry;
mod todos;
mod trusted_folders;
mod workspaces;

#[cfg(test)]
mod agent_log_todos_tests;
#[cfg(test)]
mod daemon_tests;
#[cfg(test)]
mod design_fetch_tests;
#[cfg(test)]
mod design_tests;
#[cfg(test)]
mod devices_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod harness_events_tests;
#[cfg(test)]
mod now_tests;
#[cfg(test)]
mod peer_tests;
#[cfg(test)]
mod peers_dialing_tests;
#[cfg(test)]
mod peers_tests;
#[cfg(test)]
mod phase_delivery_tests;
#[cfg(test)]
mod resume_tests;
#[cfg(test)]
mod review_surface_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod runner_pty_tests;
#[cfg(test)]
mod spawn_env_tests;
#[cfg(test)]
mod structured_tests;
#[cfg(test)]
mod structured_trust_tests;
#[cfg(test)]
mod telemetry_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trusted_folders_tests;

pub use context::{ConnectionOrigin, RequestContext};
pub(crate) use peer_scope::{PEER_SCOPE, check as check_peer_scope};

/// The sink a streaming command passes beside its request.
pub enum ClientStream {
    Unit(Box<dyn StreamSink<()>>),
    Pty(Box<dyn StreamSink<PtyEvent>>),
    Claude(Box<dyn StreamSink<ClaudeEvent>>),
    Opencode(Box<dyn StreamSink<OpencodeEvent>>),
    Structured(Box<dyn StreamSink<StructuredStreamItem>>),
}

/// Shared handles to the daemon pieces the commands need. Held in an `Arc`:
/// each request clones that one pointer, not the handles.
pub struct Dispatcher {
    pub(crate) db: Arc<Database>,
    pub(crate) rooms: Arc<RoomStore>,
    pub(crate) rooms_loader: Arc<RoomsLoader>,
    /// Shares its watch table with the daemon's own `WatcherManager`.
    pub(crate) watcher: WatcherManager,
    /// The daemon's settings state (the same `Arc`).
    pub(crate) spawn_env: Arc<SpawnEnvState>,
    pub(crate) harness_config: HarnessConfig,
    /// The daemon's event sink (shared with the daemon's own pieces).
    pub(crate) events: SharedEventSink,
    /// The design preview's state (the same `Arc` the daemon holds).
    pub(crate) preview: Arc<PreviewState>,
    /// Where the preview server listens; set once at build, so a copy is exact.
    pub(crate) preview_endpoint: PreviewEndpoint,
    /// The harness runner (the same `Arc` the daemon holds).
    pub(crate) harness_runner: Arc<HarnessRunner>,
    /// The structured harnesses' open permission dialogs (the same `Arc`; #937).
    pub(crate) structured: Arc<StructuredPermissions>,
    /// Their open questions (the same `Arc`; #1169).
    pub(crate) questions: Arc<StructuredQuestions>,
    pub(crate) structured_stream: Arc<crate::structured::stream::StructuredStream>,
    /// The phase machine's service (the same `Arc`).
    pub(crate) phase: Arc<PhaseService>,
    /// The plan-usage model (the same `Arc`; #900).
    pub(crate) plan_usage: Arc<crate::plan_usage::PlanUsageState>,
    /// The delivery worker's handle (a clone sharing the daemon's worker).
    pub(crate) delivery: DeliveryHandle,
    /// The event seq stamper (the same `Arc`).
    pub(crate) event_seq: Arc<SeqEventSink>,
    /// The daemon's PTYs; a clone shares the daemon's registry.
    pub(crate) pty: PtyManager,
    /// Claude's JSONL tails; a clone shares the daemon's registry.
    pub(crate) claude: ClaudeEventsManager,
    /// opencode's SSE adapters; a clone shares them.
    pub(crate) opencode: OpencodeEventsManager,
    /// The opencode sidecars; a clone shares them.
    pub(crate) sidecars: OpencodeSidecarManager,
    /// The Hermes `state.db` tails; a clone shares them.
    pub(crate) hermes_actions: HermesActionsManager,
    /// The agent API's bind outcome; set once at build, so a copy is exact.
    pub(crate) agent_endpoint: AgentApiEndpoint,
    /// The agent API's state (the same `Arc`); `None` when it never bound.
    pub(crate) agent_api: Option<Arc<AgentApiState>>,
    /// The stop signal (the same `Arc`; #798).
    pub(crate) lifecycle: Arc<Lifecycle>,
    /// The daemon id and host name (#976), for the status reply.
    pub(crate) identity: crate::daemon_id::DaemonIdentity,
    /// The optional workspace root (#981).
    pub(crate) workspaces: crate::workspaces::Workspaces,
    /// The paired devices and the open pairing (#977; the same store).
    pub(crate) devices: crate::devices::Devices,
    /// The links this daemon dials (the same `Arc`; #1109).
    pub(crate) peer_links: Arc<PeerLinks>,
    /// The data dir, where the TLS identity lives (#977); loaded on first need.
    pub(crate) data_dir: std::path::PathBuf,
    /// The network listener and the accept setting (the same `Arc`; #1208).
    pub(crate) accept: Arc<AcceptService>,
}

impl Dispatcher {
    /// The handles of a built daemon; later groups extend this.
    #[must_use]
    pub fn from_daemon(d: &Daemon) -> Self {
        Self {
            db: Arc::clone(&d.db),
            rooms: Arc::clone(&d.rooms),
            rooms_loader: Arc::clone(&d.rooms_loader),
            watcher: d.watcher.clone(),
            spawn_env: Arc::clone(&d.spawn_env),
            harness_config: d.harness_config.clone(),
            events: Arc::clone(&d.events),
            preview: Arc::clone(&d.preview),
            preview_endpoint: d.preview_endpoint.clone(),
            harness_runner: Arc::clone(&d.harness_runner),
            structured: Arc::clone(&d.structured),
            questions: Arc::clone(&d.questions),
            structured_stream: Arc::clone(&d.structured_stream),
            phase: Arc::clone(&d.phase),
            plan_usage: Arc::clone(&d.plan_usage),
            delivery: d.delivery.clone(),
            event_seq: Arc::clone(&d.event_seq),
            pty: d.pty.clone(),
            claude: d.claude.clone(),
            opencode: d.opencode.clone(),
            sidecars: d.sidecars.clone(),
            hermes_actions: d.hermes_actions.clone(),
            agent_endpoint: d.agent_endpoint.clone(),
            agent_api: d.agent_api.clone(),
            lifecycle: Arc::clone(&d.lifecycle),
            identity: d.identity.clone(),
            workspaces: d.workspaces.clone(),
            devices: d.devices.clone(),
            peer_links: Arc::clone(&d.peer_links),
            data_dir: d.data_dir.clone(),
            accept: Arc::clone(&d.accept),
        }
    }

    /// Whether `request` can await anything that yields (#920). Decided from
    /// the request alone, before anything runs: `DaemonLink::request_now`
    /// refuses a request this says yields, so a refusal has no effect and
    /// does not depend on timing. Each group's `yields` is the table.
    #[must_use]
    pub fn yields(request: &Request) -> bool {
        match request {
            Request::Rooms(r) => rooms::yields(r),
            Request::Git(r) => git::yields(r),
            Request::Fs(r) => fs::yields(r),
            Request::SpawnEnv(r) => spawn_env::yields(r),
            Request::Resume(r) => resume::yields(r),
            Request::HermesProfile(r) => hermes_profile::yields(r),
            Request::HarnessArgv(r) => harness_argv::yields(r),
            Request::ReviewSurface(r) => review_surface::yields(r),
            Request::Review(r) => review::yields(r),
            Request::Phase(r) => phase::yields(r),
            Request::Delivery(r) => delivery::yields(r),
            Request::Runner(r) => runner::yields(r),
            Request::Pty(r) => pty::yields(r),
            Request::HarnessEvents(r) => harness_events::yields(r),
            Request::HermesActions(r) => hermes_actions::yields(r),
            Request::HarnessLog(r) => harness_log::yields(r),
            Request::Todos(r) => todos::yields(r),
            Request::AgentApi(r) => agent_api::yields(r),
            Request::Design(r) => design::yields(r),
            Request::Daemon(r) => daemon::yields(r),
            Request::PlanUsage(r) => plan_usage::yields(r),
            Request::Structured(r) => structured::yields(r),
            Request::Workspaces(r) => workspaces::yields(r),
            Request::Devices(r) => devices::yields(r),
            Request::Accept(r) => accept::yields(r),
            Request::Telemetry(r) => telemetry::yields(r),
            Request::Peers(r) => peers::yields(r),
            Request::Peer(r) => peer::yields(r),
        }
    }

    /// Runs one request with `ConnectionOrigin::Local`. Only the local
    /// pipe/socket server and in-process callers may use it; a network
    /// transport (slice 3, #978) must call `dispatch_with` with
    /// `ConnectionOrigin::Remote`. Commands that do blocking work need a
    /// tokio runtime.
    pub fn dispatch(
        self: &Arc<Self>,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.dispatch_from(None, request, stream)
    }

    /// Like `dispatch`, for a request that arrived on socket connection
    /// `client` (`Table::client_id`, the id streams expose as
    /// `ClientView.client`); `None` = no socket connection. Always
    /// `ConnectionOrigin::Local`: the same restriction as `dispatch`, a
    /// network transport must call `dispatch_with` with `Remote`.
    pub fn dispatch_from(
        self: &Arc<Self>,
        client: Option<u64>,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.dispatch_with(RequestContext::local(client), request, stream)
    }

    /// The one exhaustive match. `ctx.client` is read by the phase group
    /// (#983: the induced-output mute is per client), `ctx.origin` by the
    /// devices group (#977), the accept group (#1208), the peers group (#1108) and spawn-env's
    /// `defaultCwd` (#1022). Which origin may send which group is checked
    /// before everything else (`peer_scope`).
    pub fn dispatch_with(
        self: &Arc<Self>,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let this = Arc::clone(self);
        async move {
            let name = request.name_parts();
            check_peer_scope(&ctx.origin, &request)?;
            // A remote origin's paths are checked before any handler runs
            // (#982); a local origin skips this entirely.
            if let ConnectionOrigin::Remote { device_id } = &ctx.origin {
                remote_scope::gate(&this, device_id, name, &request).await?;
            }
            match request {
                Request::Rooms(r) => {
                    reject_stream(name, stream.as_ref())?;
                    rooms::dispatch(&this, r).await
                }
                Request::Git(r) => git::dispatch(&this, name, r, stream).await,
                Request::Fs(r) => {
                    reject_stream(name, stream.as_ref())?;
                    fs::dispatch(&this, r).await
                }
                Request::SpawnEnv(r) => {
                    reject_stream(name, stream.as_ref())?;
                    spawn_env::dispatch(&this, &ctx.origin, r).await
                }
                Request::Resume(r) => {
                    reject_stream(name, stream.as_ref())?;
                    resume::dispatch(&this, r).await
                }
                Request::HermesProfile(r) => {
                    reject_stream(name, stream.as_ref())?;
                    hermes_profile::dispatch(&this, r).await
                }
                Request::HarnessArgv(r) => {
                    reject_stream(name, stream.as_ref())?;
                    harness_argv::dispatch(&this, r).await
                }
                Request::ReviewSurface(r) => {
                    reject_stream(name, stream.as_ref())?;
                    review_surface::dispatch(&this, r).await
                }
                Request::Review(r) => {
                    reject_stream(name, stream.as_ref())?;
                    review::dispatch(&this, r).await
                }
                Request::Phase(r) => {
                    reject_stream(name, stream.as_ref())?;
                    phase::dispatch(&this, ctx.client, r).await
                }
                Request::Delivery(r) => {
                    reject_stream(name, stream.as_ref())?;
                    delivery::dispatch(&this, r).await
                }
                Request::Runner(r) => runner::dispatch(&this, name, r, stream).await,
                Request::Pty(r) => {
                    reject_stream(name, stream.as_ref())?;
                    pty::dispatch(&this, r).await
                }
                Request::HarnessEvents(r) => harness_events::dispatch(&this, name, r, stream).await,
                Request::HermesActions(r) => {
                    reject_stream(name, stream.as_ref())?;
                    hermes_actions::dispatch(&this, r).await
                }
                Request::HarnessLog(r) => {
                    reject_stream(name, stream.as_ref())?;
                    harness_log::dispatch(&this, r).await
                }
                Request::Todos(r) => {
                    reject_stream(name, stream.as_ref())?;
                    todos::dispatch(&this, r).await
                }
                Request::AgentApi(r) => {
                    reject_stream(name, stream.as_ref())?;
                    agent_api::dispatch(&this, r).await
                }
                Request::Design(r) => design::dispatch(&this, name, r, stream).await,
                Request::Daemon(r) => {
                    reject_stream(name, stream.as_ref())?;
                    daemon::dispatch(&this, &r)
                }
                Request::PlanUsage(r) => {
                    reject_stream(name, stream.as_ref())?;
                    plan_usage::dispatch(&this, &r)
                }
                Request::Structured(r) => {
                    structured::dispatch(&this, &ctx.origin, name, r, stream).await
                }
                Request::Workspaces(r) => {
                    reject_stream(name, stream.as_ref())?;
                    workspaces::dispatch(&this, r).await
                }
                Request::Devices(r) => {
                    reject_stream(name, stream.as_ref())?;
                    devices::dispatch(&this, &ctx.origin, r).await
                }
                Request::Accept(r) => {
                    reject_stream(name, stream.as_ref())?;
                    accept::dispatch(&this, &ctx.origin, r).await
                }
                Request::Telemetry(r) => {
                    reject_stream(name, stream.as_ref())?;
                    telemetry::dispatch(&this, r).await
                }
                Request::Peers(r) => {
                    reject_stream(name, stream.as_ref())?;
                    peers::dispatch(&this, &ctx.origin, r).await
                }
                Request::Peer(r) => {
                    reject_stream(name, stream.as_ref())?;
                    peer::dispatch(&this, &ctx.origin, r).await
                }
            }
        }
        .boxed()
    }
}

/// A request that takes no stream refuses one.
fn reject_stream(name: RequestName, stream: Option<&ClientStream>) -> Result<(), String> {
    match stream {
        None => Ok(()),
        Some(_) => Err(format!("{name} does not take a stream")),
    }
}

/// The error for a request that needs a stream and got none; the streaming
/// groups use it when they match on the stream kind.
fn missing_stream(name: RequestName) -> String {
    format!("{name} needs a stream")
}

/// Decodes a command argument that travelled as JSON, with the message a
/// bad argument carried when Tauri decoded it.
fn arg<T: serde::de::DeserializeOwned>(
    command: &str,
    name: &str,
    value: serde_json::Value,
) -> Result<T, String> {
    serde_json::from_value(value)
        .map_err(|e| format!("invalid args `{name}` for command `{command}`: {e}"))
}

/// Serializes a command's result into a JSON reply.
fn json<T: serde::Serialize>(v: &T) -> Response {
    serde_json::to_value(v)
        .map(skein_proto::Reply::Json)
        .map_err(|e| e.to_string())
}

tokio::task_local! {
    /// The request `request_now` is polling once (#920). Inside it nothing may
    /// be queued on the blocking pool: that work would run detached, and
    /// whether it finished before the poll would be a race.
    static NOW_POLL: RequestName;
}

/// Polls `fut` once the way `DaemonLink::request_now` does (#920): `None` when
/// it is pending. Blocking work started meanwhile is refused, not queued.
pub(crate) fn poll_once_now<T>(name: RequestName, fut: BoxFuture<'static, T>) -> Option<T> {
    NOW_POLL.sync_scope(name, || fut.now_or_never())
}

/// The error for work that needs the blocking pool during a `request_now` poll.
fn refuse_in_now_poll() -> Result<(), String> {
    match NOW_POLL.try_with(|name| *name) {
        Ok(name) => Err(format!("{name} would yield; use request")),
        Err(_) => Ok(()),
    }
}

/// `tokio::task::spawn_blocking` for dispatch arms: refuses, queueing nothing,
/// while `request_now` polls (the backstop for a `yields` table that is wrong).
fn spawn_guarded<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<tokio::task::JoinHandle<T>, String> {
    refuse_in_now_poll()?;
    Ok(tokio::task::spawn_blocking(f))
}

/// Runs blocking work on the blocking pool, flattening the join error.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    spawn_guarded(f)?.await.map_err(|e| e.to_string())?
}
