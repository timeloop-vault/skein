//! Wire types shared by skeind and its clients (issue #580). The `hello`
//! handshake is #584; no wire framing is defined here.
//!
//! What lives here: pure data only. A type belongs in this crate when it
//! derives serde `Serialize`/`Deserialize` and has no logic beyond std-only
//! impls; anything with server-side behaviour (defaulting, validation,
//! storage) stays in `skein-daemon`, which re-exports these at their
//! original paths. The types are versioned as a set by [`PROTO_VERSION`].

pub mod accept;
pub mod design_fetch;
pub mod devices;
pub mod events;
pub mod folder_trust;
pub mod harness_kind;
pub mod harness_log;
pub mod harness_started;
pub mod harness_update;
pub mod lifecycle;
pub mod peer;
pub mod peers;
pub mod plan_usage;
pub mod request;
pub mod resume;
pub mod room_commands;
pub mod room_mutations;
pub mod rooms;
pub mod spawn_env;
pub mod streams;
pub mod structured;
pub mod telemetry;
pub mod wire;
pub mod workspaces;

pub use events::{LoggedEvent, Replay, Sequenced};
pub use lifecycle::{DaemonStatus, RunningHarness};
pub use plan_usage::{PlanUsage, PlanUsageWindow};
pub use request::{Reply, Request, RequestName, Response};
pub use wire::{Endpoint, FrameHeader, FrameKind, RemoteEndpoint, WireError};

/// The protocol version the `hello` handshake carries (#795); exact match.
///
/// 8 since #937: `structured` requests, `Harness.front_end`. 9 since #938:
/// the `structured` attach/detach requests, the Structured stream kind,
/// `HarnessUpdate`. 10 since #758: eight more room commands (`StartShell`,
/// `SetShellClaim`, `ReleaseShellClaim`, `DeleteRoom`, `SetRoomRetired`,
/// `RepointRoom`, `RenameHarness`, `SetActiveHarness`). 11 since #947: the
/// `structured` request `SetConfigOption` and the `ConfigOptionUpdate`
/// harness update. 12 since #842: `Harness.last_size` (`TermSize`); it also removed the
/// `rooms` `apply` request (and its mutation types) and the ensure request's
/// `run_shell` field (#970). 13 since #976: `HelloReply::Ok` `daemonId` and `hostName`,
/// and the same two on `DaemonStatus`. 14 since #977: the `devices` request group
/// (`openPairing`, `list`, `revoke`) and its reply types. 15 since #991: the
/// `fs` requests resolvePaths and pathInRoom. 16 since #992: the `design`
/// request `fetch` and its `Reply::Bytes` layout (`design_fetch`). 17 since #344:
/// the `telemetry` request group (`rollup`); #1107 joins it before any release
/// carried 17: daemon-to-daemon links (`Hello.daemon_id`, `ClientKind::Daemon`,
/// `Capability::Peer`, `HelloReply::Refused.code`, `ClientCall::Peer`, the
/// `peers` and `peer` request groups with their replies and event, and
/// `daemon_id` on the attribution records).
/// #1120 added the `structured` requests `folderTrust` and
/// `folderTrustAccept` and `folder_trust` to 17 without a bump, because no
/// release carried 17. #963 added `Harness.session_options` the same way, and
/// #1134 the `structured` requests `trustedFolders` and `trustedFolderRemove`.
/// 18 since #1169: the `structured` requests `questions` and `questionAnswer`
/// and the `question_request`, `question_resolved` and `form_declined` updates;
/// #1170 added `images` on the delivery request `sendPrompt` and `size` on the
/// image content block to 18 without a bump, because no release carried 18.
/// 19 since #1208: the `accept` request group (`status`, `set`), its reply and
/// the `skein://accept-changed` and `skein://device-paired` events; #1209 added
/// `os` (`HostOs`) on the hello reply `HelloReply::Ok` to 19 without a bump,
/// because no release carried 19; #1210 added the `accept` request `localInfo`
/// and `AcceptStatus.app_connected` the same way.
pub const PROTO_VERSION: u32 = 19;
