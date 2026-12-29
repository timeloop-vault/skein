//! The experimental "structured" Claude mode (#937): skeind runs the ACP
//! adapter `@agentclientprotocol/claude-agent-acp` as a plain child with
//! piped stdio and speaks [`crate::acp`] to it.
//!
//! [`adapter`] finds the adapter and checks its version, [`process`] spawns and
//! stops it, and [`session`] owns one session from start to stop, reporting
//! through [`events`]; [`probe`] asks a live one
//! whether its Claude Code still runs. [`permissions`] keeps a
//! session's open permission dialogs (the runner's `StructuredPermissionSink`)
//! and feeds the phase machine; [`questions`] is its sibling for
//! `AskUserQuestion` (read from the form by `question_form`), and both move the
//! phase through `dialog_phase`. [`permission_seams`] is what they need from
//! the runner and the disk.

pub mod adapter;
pub(crate) mod agent_gone;
pub(crate) mod brings;
pub(crate) mod config_options;
pub mod dialog_phase;
pub mod events;
pub mod permission_seams;
pub mod permissions;
pub(crate) mod probe;
pub mod process;
pub(crate) mod question_form;
pub mod questions;
pub mod session;
pub mod shim;
pub mod stream;
pub mod translate;
pub(crate) mod trust;

#[cfg(test)]
mod agent_gone_tests;
#[cfg(test)]
mod image_replay_tests;
#[cfg(test)]
mod permissions_tests;
#[cfg(test)]
mod probe_tests;
#[cfg(test)]
mod questions_tests;
#[cfg(test)]
mod session_agent_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;
