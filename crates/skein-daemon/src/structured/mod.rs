//! The experimental "structured" Claude mode (#937): skeind runs the ACP
//! adapter `@agentclientprotocol/claude-agent-acp` as a plain child with
//! piped stdio and speaks [`crate::acp`] to it.
//!
//! [`adapter`] finds the adapter and checks its version, [`process`] spawns and
//! stops it, and [`session`] owns one session from start to stop, reporting
//! through [`events`]. [`permissions`] keeps a
//! session's open permission dialogs (the runner's `StructuredPermissionSink`)
//! and feeds the phase machine; [`permission_seams`] is what it needs from the
//! runner and the disk.

pub mod adapter;
pub(crate) mod brings;
pub(crate) mod config_options;
pub mod events;
pub mod permission_seams;
pub mod permissions;
pub mod process;
pub mod session;
pub mod shim;
pub mod stream;
pub mod translate;
pub(crate) mod trust;

#[cfg(test)]
mod permissions_tests;
#[cfg(test)]
mod session_agent_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;
