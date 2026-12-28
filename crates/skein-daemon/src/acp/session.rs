//! Typed wrappers over [`Connection::request`] for the ACP v1 session setup
//! methods.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use super::connection::{AcpError, Connection, Reply};
use super::wire::PROTOCOL_VERSION;

const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);
const SESSION_TIMEOUT: Duration = Duration::from_secs(60);
/// `session/load` replays the whole history before it answers.
const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
/// `session/status` answers in about a millisecond, mid-turn too.
const STATUS_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct InitializeReply {
    pub protocol_version: u64,
    pub agent_capabilities: Value,
    pub agent_info: Value,
    pub auth_methods: Value,
}

#[derive(Debug, Clone)]
pub struct NewSession<'a> {
    pub cwd: &'a str,
    pub mcp_servers: Value,
    /// Goes out as `configOptions: [{configId: "mode", value}]`.
    pub mode: Option<&'a str>,
    /// Goes out as `_meta.claudeCode.options`.
    pub claude_options: Option<Value>,
}

/// For `session/resume` and `session/load`.
#[derive(Debug, Clone)]
pub struct ExistingSession<'a> {
    pub session_id: &'a str,
    pub cwd: &'a str,
    pub mcp_servers: Value,
    pub claude_options: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionStarted {
    pub session_id: String,
    /// The whole reply (modes, configOptions, adapter extensions).
    pub raw: Value,
}

pub fn initialize(
    conn: &Connection,
    client_name: &str,
    client_version: &str,
) -> Result<InitializeReply, AcpError> {
    let params = json!({
        "protocolVersion": PROTOCOL_VERSION,
        // Without `form` the adapter disables `AskUserQuestion`; `url` is not served.
        "clientCapabilities": {"elicitation": {"form": {}}},
        "clientInfo": {"name": client_name, "version": client_version},
    });
    let raw = conn.request("initialize", params, INITIALIZE_TIMEOUT)?;
    let version = raw.get("protocolVersion").and_then(Value::as_u64);
    if version != Some(PROTOCOL_VERSION) {
        return Err(AcpError::Protocol(format!(
            "agent speaks protocol version {version:?}, this client speaks {PROTOCOL_VERSION}"
        )));
    }
    let field = |key: &str| raw.get(key).cloned().unwrap_or(Value::Null);
    Ok(InitializeReply {
        protocol_version: PROTOCOL_VERSION,
        agent_capabilities: field("agentCapabilities"),
        agent_info: field("agentInfo"),
        auth_methods: field("authMethods"),
    })
}

fn claude_meta(options: Option<Value>) -> Option<Value> {
    options.map(|o| json!({"claudeCode": {"options": o}}))
}

pub fn new_session(conn: &Connection, new: NewSession<'_>) -> Result<SessionStarted, AcpError> {
    let mut params = json!({"cwd": new.cwd, "mcpServers": new.mcp_servers});
    if let Some(mode) = new.mode {
        params["configOptions"] = json!([{"configId": "mode", "value": mode}]);
    }
    if let Some(meta) = claude_meta(new.claude_options) {
        params["_meta"] = meta;
    }
    let raw = conn.request("session/new", params, SESSION_TIMEOUT)?;
    let session_id = raw
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| AcpError::Protocol("session/new reply has no sessionId".into()))?
        .to_owned();
    Ok(SessionStarted { session_id, raw })
}

/// The session's id and the request params of `session/resume` and
/// `session/load`.
fn existing_params(session: ExistingSession<'_>) -> (String, Value) {
    let mut params = json!({
        "sessionId": session.session_id,
        "cwd": session.cwd,
        "mcpServers": session.mcp_servers,
    });
    if let Some(meta) = claude_meta(session.claude_options) {
        params["_meta"] = meta;
    }
    (session.session_id.to_owned(), params)
}

/// `session/resume`: continues a session without replaying its history.
/// Structured starts use [`load_session`] instead.
pub fn resume_session(
    conn: &Connection,
    session: ExistingSession<'_>,
) -> Result<SessionStarted, AcpError> {
    let (session_id, params) = existing_params(session);
    let raw = conn.request("session/resume", params, SESSION_TIMEOUT)?;
    Ok(SessionStarted { session_id, raw })
}

/// `session/load`: the agent replays history as `session/update` notifications
/// before it replies. `history_end` runs on the reader thread when the reply
/// arrives: what the handler got before it is history, what comes after is
/// live.
pub fn load_session(
    conn: &Connection,
    session: ExistingSession<'_>,
    history_end: impl FnOnce() + Send + 'static,
) -> Result<SessionStarted, AcpError> {
    let (session_id, params) = existing_params(session);
    let raw = conn.request_marking_reply("session/load", params, LOAD_TIMEOUT, history_end)?;
    Ok(SessionStarted { session_id, raw })
}

/// `session/set_config_option`: the reply is `{configOptions: [...]}`, the full
/// list after the change.
///
/// # Errors
/// The agent's error (an unknown id or value is -32602), or a closed
/// connection.
pub fn set_config_option(
    conn: &Connection,
    session_id: &str,
    config_id: &str,
    value: &str,
) -> Result<Value, AcpError> {
    conn.request(
        "session/set_config_option",
        json!({"sessionId": session_id, "configId": config_id, "value": value}),
        INITIALIZE_TIMEOUT,
    )
}

pub fn set_mode(conn: &Connection, session_id: &str, mode_id: &str) -> Result<Value, AcpError> {
    conn.request(
        "session/set_mode",
        json!({"sessionId": session_id, "modeId": mode_id}),
        INITIALIZE_TIMEOUT,
    )
}

/// `session/status`: the session's status string (`open` while its Claude Code
/// lives). Waits on the caller's channel: an `Err` sent on `tx` ends the wait
/// and is returned.
///
/// # Errors
/// The agent's error, a timeout, a reply without a status or a closed
/// connection.
pub fn session_status(
    conn: &Connection,
    session_id: &str,
    tx: &Sender<Reply>,
    rx: &Receiver<Reply>,
) -> Result<String, AcpError> {
    let params = json!({"sessionId": session_id});
    let reply = conn.request_on(
        "session/status",
        params,
        STATUS_TIMEOUT,
        tx.clone(),
        rx,
        None,
    )?;
    reply
        .get("status")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AcpError::Protocol("session/status reply has no status".into()))
}
