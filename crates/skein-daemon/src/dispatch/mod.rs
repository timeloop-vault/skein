//! The request dispatcher (#794): the one place a client's [`Request`] is
//! turned into a call on the daemon's pieces. Every link (the in-process one,
//! the socket later) ends here, so there is one code path per command.
//!
//! Groups: rooms, git, fs, spawn env, resume, hermes profile, harness argv,
//! review surface, review, phase, delivery, runner, pty, harness events,
//! hermes actions, harness log, todos, agent API, design, daemon, plan usage
//! and structured.
//!
//! Adding a command group: a file in `skein-proto`'s `request/`, a module
//! here that takes the group's request enum, and one arm in [`Dispatcher::dispatch`].

use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use skein_proto::{Request, RequestName, Response};

use crate::agent_api::AgentApiState;
use crate::agent_api::state::AgentApiEndpoint;
use crate::boot_resume::BootResume;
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
use crate::prompt_delivery::DeliveryHandle;
use crate::pty::{PtyEvent, PtyManager};
use crate::room_store::RoomStore;
use crate::spawn_env::state::SpawnEnvState;
use crate::stream_sink::StreamSink;
use crate::structured::permissions::StructuredPermissions;
use crate::watcher::WatcherManager;

mod agent_api;
mod daemon;
mod delivery;
mod design;
mod fs;
mod git;
mod harness_argv;
mod harness_events;
mod harness_log;
mod hermes_actions;
mod hermes_profile;
mod phase;
mod plan_usage;
mod pty;
mod resume;
mod review;
mod review_surface;
mod rooms;
mod runner;
mod spawn_env;
mod structured;
mod todos;

#[cfg(test)]
mod agent_log_todos_tests;
#[cfg(test)]
mod daemon_tests;
#[cfg(test)]
mod design_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod harness_events_tests;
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
pub(crate) mod test_support;
#[cfg(test)]
mod tests;

/// The sink a streaming command passes beside its request.
pub enum ClientStream {
    Unit(Box<dyn StreamSink<()>>),
    Pty(Box<dyn StreamSink<PtyEvent>>),
    Claude(Box<dyn StreamSink<ClaudeEvent>>),
    Opencode(Box<dyn StreamSink<OpencodeEvent>>),
}

/// Shared handles to the daemon pieces the commands need. Held in an `Arc`:
/// each request clones that one pointer, not the handles.
pub struct Dispatcher {
    pub(crate) db: Arc<Database>,
    pub(crate) rooms: Arc<RoomStore>,
    pub(crate) boot_resume: Arc<BootResume>,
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
}

impl Dispatcher {
    /// The handles of a built daemon; later groups extend this.
    #[must_use]
    pub fn from_daemon(d: &Daemon) -> Self {
        Self {
            db: Arc::clone(&d.db),
            rooms: Arc::clone(&d.rooms),
            boot_resume: Arc::clone(&d.boot_resume),
            watcher: d.watcher.clone(),
            spawn_env: Arc::clone(&d.spawn_env),
            harness_config: d.harness_config.clone(),
            events: Arc::clone(&d.events),
            preview: Arc::clone(&d.preview),
            preview_endpoint: d.preview_endpoint.clone(),
            harness_runner: Arc::clone(&d.harness_runner),
            structured: Arc::clone(&d.structured),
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
        }
    }

    /// Runs one request. Commands that do blocking work need a tokio runtime.
    pub fn dispatch(
        self: &Arc<Self>,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let this = Arc::clone(self);
        async move {
            let name = request.name_parts();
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
                    spawn_env::dispatch(&this, r).await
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
                    phase::dispatch(&this, r).await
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
                    reject_stream(name, stream.as_ref())?;
                    structured::dispatch(&this, r).await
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

/// Runs blocking work on the blocking pool, flattening the join error.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}
