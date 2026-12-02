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

pub mod delivery;
pub mod fs;
pub mod git;
pub mod harness_argv;
pub mod harness_events;
pub mod hermes_actions;
pub mod hermes_profile;
pub mod phase;
pub mod pty;
pub mod resume;
pub mod review;
pub mod review_surface;
pub mod rooms;
pub mod runner;
pub mod spawn_env;

pub use delivery::DeliveryRequest;
pub use fs::FsRequest;
pub use git::GitRequest;
pub use harness_argv::HarnessArgvRequest;
pub use harness_events::HarnessEventsRequest;
pub use hermes_actions::HermesActionsRequest;
pub use hermes_profile::HermesProfileRequest;
pub use phase::PhaseRequest;
pub use pty::PtyRequest;
pub use resume::ResumeRequest;
pub use review::ReviewRequest;
pub use review_surface::ReviewSurfaceRequest;
pub use rooms::RoomsRequest;
pub use runner::RunnerRequest;
pub use spawn_env::SpawnEnvRequest;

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
}

impl Request {
    /// The group and command, for error messages: `rooms.load`.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Rooms(r) => format!("rooms.{}", r.name()),
            Self::Git(r) => format!("git.{}", r.name()),
            Self::Fs(r) => format!("fs.{}", r.name()),
            Self::SpawnEnv(r) => format!("spawnEnv.{}", r.name()),
            Self::Resume(r) => format!("resume.{}", r.name()),
            Self::HermesProfile(r) => format!("hermesProfile.{}", r.name()),
            Self::HarnessArgv(r) => format!("harnessArgv.{}", r.name()),
            Self::ReviewSurface(r) => format!("reviewSurface.{}", r.name()),
            Self::Review(r) => format!("review.{}", r.name()),
            Self::Phase(r) => format!("phase.{}", r.name()),
            Self::Delivery(r) => format!("delivery.{}", r.name()),
            Self::Runner(r) => format!("runner.{}", r.name()),
            Self::Pty(r) => format!("pty.{}", r.name()),
            Self::HarnessEvents(r) => format!("harnessEvents.{}", r.name()),
            Self::HermesActions(r) => format!("hermesActions.{}", r.name()),
        }
    }
}

/// What a request answers with on success.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    Json(serde_json::Value),
    /// Raw bytes, for the commands that return an image.
    Bytes(Vec<u8>),
}

/// A request's outcome; the error is the command's own message.
pub type Response = Result<Reply, String>;

#[cfg(test)]
mod tests;
