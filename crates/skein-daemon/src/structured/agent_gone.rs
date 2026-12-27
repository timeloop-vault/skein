//! Telling from an ACP error that the Claude Code behind a session is gone
//! (#1150). The adapter runs Claude Code as its child, stays alive when that
//! child dies and never starts another, so nothing else ends such a session.

use crate::acp::AcpError;

/// The code the adapter answers any request for a session it deleted with
/// ("Resource not found"), read from `claude-agent-acp` 0.117.0.
const RESOURCE_NOT_FOUND: i64 = -32002;
/// JSON-RPC's internal error: only the messages below mean the agent is gone.
const INTERNAL_ERROR: i64 = -32603;
/// Parts of the messages of [`INTERNAL_ERROR`] that do, lower case, read from
/// `claude-agent-acp` 0.117.0. The wording is upstream's and may change.
const PROCESS_EXITED: &str = "process exited unexpectedly";
const SESSION_ENDED: &str = "session has ended";

/// The agent behind the session that answered `error` is gone. False for a
/// closed connection: its reader ends the session itself.
#[must_use]
pub fn is_agent_gone(error: &AcpError) -> bool {
    match error {
        AcpError::Rpc {
            code: RESOURCE_NOT_FOUND,
            ..
        } => true,
        AcpError::Rpc {
            code: INTERNAL_ERROR,
            message,
        } => {
            let message = message.to_lowercase();
            message.contains(PROCESS_EXITED) || message.contains(SESSION_ENDED)
        }
        _ => false,
    }
}

/// What a log line may say of `error`: its variant and JSON-RPC code. Never
/// the message: it is outside text that can carry account data.
pub(crate) fn log_fields(error: &AcpError) -> (&'static str, Option<i64>) {
    match error {
        AcpError::Closed => ("closed", None),
        AcpError::Timeout => ("timeout", None),
        AcpError::Rpc { code, .. } => ("rpc", Some(*code)),
        AcpError::Protocol(_) => ("protocol", None),
        AcpError::Io(_) => ("io", None),
        AcpError::NotPending => ("not_pending", None),
    }
}
