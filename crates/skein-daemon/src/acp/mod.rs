//! A client for the Agent Client Protocol (ACP, v1), the wire the structured
//! claude mode (#937) speaks to the adapter `@agentclientprotocol/claude-agent-acp`.
//!
//! This is a self-contained, process-free module: it is generic over
//! `Read`/`Write`, spawns nothing, touches no files and knows nothing about
//! harnesses. Later steps hand it the adapter's stdio.
//!
//! It is hand-rolled (serde + std threads, no tokio) because the official
//! crate churns between releases and the adapter emits extensions of its
//! own: a `session/update` keeps its `update` as raw JSON and exposes only
//! the tag, so an unknown tag is tolerated instead of failing a parse.
//!
//! Framing is newline-delimited JSON-RPC 2.0: one JSON object per line, `\n`
//! terminated, no headers. [`Connection`] runs one reader thread
//! (`skein-acp-read`, fed by `skein-acp-pump`) that routes responses to the
//! callers waiting for them and hands notifications and agent requests to an
//! [`AcpHandler`], and one writer thread (`skein-acp-write`) that alone writes
//! to the agent, so a caller never blocks on the pipe.
//!
//! Message bodies are private data (prompts, file contents, tool output).
//! They are never logged, at any level: a malformed line is reported by its
//! length only.

mod connection;
mod reader;
mod session;
mod wire;
mod writer;

#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
pub(crate) mod support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod writer_tests;

pub(crate) use connection::has_text_block;
pub use connection::{AcpError, AcpHandler, CloseReason, Connection, Reply};
pub use session::{
    ExistingSession, InitializeReply, NewSession, SessionStarted, initialize, load_session,
    new_session, resume_session, session_status, set_config_option, set_mode,
};
pub use wire::{
    ElicitationOutcome, ElicitationRequest, METHOD_NOT_FOUND, PROTOCOL_VERSION, PermissionOption,
    PermissionOutcome, PermissionRequest, ToolCall, update_parent_tool_use_id,
};
