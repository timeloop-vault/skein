//! The client-to-daemon request set (#794): one [`Request`] variant per
//! command group, one enum per group in its own file. A group is added with
//! a file here, a dispatch module in `skein-daemon` and one match arm.
//!
//! Field rule: a type already in this crate or std is used as is; any other
//! (a daemon-crate type) travels as `serde_json::Value` and the dispatcher
//! deserializes it. DTOs are not moved here for that.
//!
//! Wire shape: `{"group":"rooms","request":{"type":"load"}}`.

use serde::{Deserialize, Serialize};

pub mod accept;
pub mod agent_api;
pub mod daemon;
pub mod delivery;
pub mod design;
pub mod devices;
pub mod fs;
pub mod git;
pub mod harness_argv;
pub mod harness_events;
pub mod harness_log;
pub mod hermes_actions;
pub mod hermes_profile;
pub mod peers;
pub mod phase;
pub mod plan_usage;
pub mod pty;
pub mod resume;
pub mod review;
pub mod review_surface;
pub mod rooms;
pub mod runner;
pub mod spawn_env;
pub mod structured;
pub mod telemetry;
pub mod todos;
pub mod workspaces;

pub use crate::peer::PeerRequest;
pub use accept::AcceptRequest;
pub use agent_api::AgentApiRequest;
pub use daemon::DaemonRequest;
pub use delivery::{DeliveryRequest, PromptImage};
pub use design::DesignRequest;
pub use devices::DevicesRequest;
pub use fs::FsRequest;
pub use git::GitRequest;
pub use harness_argv::HarnessArgvRequest;
pub use harness_events::HarnessEventsRequest;
pub use harness_log::HarnessLogRequest;
pub use hermes_actions::HermesActionsRequest;
pub use hermes_profile::HermesProfileRequest;
pub use peers::{PeerLink, PeersRequest};
pub use phase::PhaseRequest;
pub use plan_usage::PlanUsageRequest;
pub use pty::PtyRequest;
pub use resume::ResumeRequest;
pub use review::ReviewRequest;
pub use review_surface::ReviewSurfaceRequest;
pub use rooms::RoomsRequest;
pub use runner::RunnerRequest;
pub use spawn_env::SpawnEnvRequest;
pub use structured::StructuredRequest;
pub use telemetry::TelemetryRequest;
pub use todos::TodosRequest;
pub use workspaces::WorkspacesRequest;

/// One call from a client to the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "group", content = "request", rename_all = "camelCase")]
pub enum Request {
    Rooms(RoomsRequest),
    Git(GitRequest),
    Fs(FsRequest),
    SpawnEnv(SpawnEnvRequest),
    Resume(ResumeRequest),
    HermesProfile(HermesProfileRequest),
    HarnessArgv(HarnessArgvRequest),
    ReviewSurface(ReviewSurfaceRequest),
    Review(ReviewRequest),
    Phase(PhaseRequest),
    Delivery(DeliveryRequest),
    Runner(RunnerRequest),
    Pty(PtyRequest),
    HarnessEvents(HarnessEventsRequest),
    HermesActions(HermesActionsRequest),
    HarnessLog(HarnessLogRequest),
    Todos(TodosRequest),
    AgentApi(AgentApiRequest),
    Design(DesignRequest),
    Daemon(DaemonRequest),
    PlanUsage(PlanUsageRequest),
    Structured(StructuredRequest),
    Workspaces(WorkspacesRequest),
    Devices(DevicesRequest),
    Accept(AcceptRequest),
    Telemetry(TelemetryRequest),
    Peers(PeersRequest),
    Peer(PeerRequest),
}

/// A request's group and command, displayed as `group.command`. It is `Copy`
/// so the dispatcher can carry it to its error paths without allocating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestName {
    group: &'static str,
    command: &'static str,
}

impl RequestName {
    #[must_use]
    pub const fn new(group: &'static str, command: &'static str) -> Self {
        Self { group, command }
    }
}

impl std::fmt::Display for RequestName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.group, self.command)
    }
}

impl Request {
    /// The group and command as a cheap value that formats as `rooms.load`;
    /// nothing is allocated until it is displayed.
    #[must_use]
    pub fn name_parts(&self) -> RequestName {
        match self {
            Self::Rooms(r) => RequestName::new("rooms", r.name()),
            Self::Git(r) => RequestName::new("git", r.name()),
            Self::Fs(r) => RequestName::new("fs", r.name()),
            Self::SpawnEnv(r) => RequestName::new("spawnEnv", r.name()),
            Self::Resume(r) => RequestName::new("resume", r.name()),
            Self::HermesProfile(r) => RequestName::new("hermesProfile", r.name()),
            Self::HarnessArgv(r) => RequestName::new("harnessArgv", r.name()),
            Self::ReviewSurface(r) => RequestName::new("reviewSurface", r.name()),
            Self::Review(r) => RequestName::new("review", r.name()),
            Self::Phase(r) => RequestName::new("phase", r.name()),
            Self::Delivery(r) => RequestName::new("delivery", r.name()),
            Self::Runner(r) => RequestName::new("runner", r.name()),
            Self::Pty(r) => RequestName::new("pty", r.name()),
            Self::HarnessEvents(r) => RequestName::new("harnessEvents", r.name()),
            Self::HermesActions(r) => RequestName::new("hermesActions", r.name()),
            Self::HarnessLog(r) => RequestName::new("harnessLog", r.name()),
            Self::Todos(r) => RequestName::new("todos", r.name()),
            Self::AgentApi(r) => RequestName::new("agentApi", r.name()),
            Self::Design(r) => RequestName::new("design", r.name()),
            Self::Daemon(r) => RequestName::new("daemon", r.name()),
            Self::PlanUsage(r) => RequestName::new("planUsage", r.name()),
            Self::Structured(r) => RequestName::new("structured", r.name()),
            Self::Workspaces(r) => RequestName::new("workspaces", r.name()),
            Self::Devices(r) => RequestName::new("devices", r.name()),
            Self::Accept(r) => RequestName::new("accept", r.name()),
            Self::Telemetry(r) => RequestName::new("telemetry", r.name()),
            Self::Peers(r) => RequestName::new("peers", r.name()),
            Self::Peer(r) => RequestName::new("peer", r.name()),
        }
    }

    /// The group and command, for error messages: `rooms.load`.
    #[must_use]
    pub fn name(&self) -> String {
        self.name_parts().to_string()
    }
}

/// What a request answers with on success.
///
/// Its serde form is NOT the wire form: `Bytes` serializes as a JSON number
/// array and the in-process link never serializes a reply at all. On the
/// socket, `skein_proto::wire::encode_response` / `decode_response` carry
/// bytes as a raw `ResponseBytes` frame and JSON in an `{"ok":..}` envelope.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Json(serde_json::Value),
    /// Raw bytes, for the commands that return an image.
    Bytes(Vec<u8>),
}

/// A request's outcome; the error is the command's own message.
///
/// Like [`Reply`], its serde form (a plain `Result`, `{"Ok":...}` /
/// `{"Err":...}`) is never the wire form: the socket uses the `{"ok":..}` /
/// `{"err":".."}` envelope of `skein_proto::wire`.
pub type Response = Result<Reply, String>;

#[cfg(test)]
mod peers_tests;
#[cfg(test)]
mod structured_tests;
#[cfg(test)]
mod tests;
