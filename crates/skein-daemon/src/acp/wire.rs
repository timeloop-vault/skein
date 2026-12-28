//! The ACP messages this client reads and writes. Everything the adapter may
//! extend (`_meta`, `update`, `content`) stays raw `serde_json::Value`.

use serde::Deserialize;
use serde_json::{Value, json};

/// The only ACP protocol version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

pub const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const INVALID_PARAMS: i64 = -32602;

/// An agent's `session/request_permission` params.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub tool_call: ToolCall,
    #[serde(default)]
    pub options: Vec<PermissionOption>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    #[serde(default)]
    pub tool_call_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub content: Value,
    #[serde(rename = "_meta", default)]
    pub meta: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

impl PermissionRequest {
    /// `toolCall._meta.claudeCode.parentToolUseId`: set when a subagent asks.
    pub fn parent_tool_use_id(&self) -> Option<&str> {
        claude_code_meta(&self.tool_call.meta)?
            .get("parentToolUseId")?
            .as_str()
    }

    /// `toolCall._meta.claudeCode.toolName`.
    pub fn tool_name(&self) -> Option<&str> {
        claude_code_meta(&self.tool_call.meta)?
            .get("toolName")?
            .as_str()
    }
}

/// `update._meta.claudeCode.parentToolUseId` of a `session/update`.
pub fn update_parent_tool_use_id(update: &Value) -> Option<&str> {
    claude_code_meta(update.get("_meta")?)?
        .get("parentToolUseId")?
        .as_str()
}

fn claude_code_meta(meta: &Value) -> Option<&Value> {
    meta.get("claudeCode")
}

/// How the client answered a permission request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionOutcome {
    Selected(String),
    Cancelled,
}

impl PermissionOutcome {
    pub(super) fn to_result(&self) -> Value {
        match self {
            Self::Selected(option_id) => {
                json!({"outcome": {"outcome": "selected", "optionId": option_id}})
            }
            Self::Cancelled => json!({"outcome": {"outcome": "cancelled"}}),
        }
    }
}

/// An agent's `elicitation/create` request: a form it asks the user to fill in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRequest {
    /// The agent's JSON-RPC request id, echoed back in the answer. Not part of
    /// the params.
    #[serde(skip)]
    pub id: Value,
    /// May be a subagent's child session.
    #[serde(default)]
    pub session_id: String,
    /// Set for a tool's question (`AskUserQuestion`); absent for other forms.
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub message: String,
    #[serde(default = "form_mode")]
    pub mode: String,
    #[serde(default)]
    pub requested_schema: Value,
}

fn form_mode() -> String {
    "form".into()
}

/// How the client answered an elicitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElicitationOutcome {
    Accept { content: Value },
    Decline,
    Cancel,
}

impl ElicitationOutcome {
    pub(super) fn to_result(&self) -> Value {
        match self {
            Self::Accept { content } => json!({"action": "accept", "content": content}),
            Self::Decline => json!({"action": "decline"}),
            Self::Cancel => json!({"action": "cancel"}),
        }
    }
}

/// One parsed incoming line.
#[derive(Debug)]
pub(super) enum Incoming {
    Response {
        id: Value,
        outcome: Result<Value, (i64, String)>,
    },
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// Parses one line; `None` when it is not a JSON-RPC object.
pub(super) fn parse_incoming(line: &[u8]) -> Option<Incoming> {
    let Value::Object(mut obj) = serde_json::from_slice::<Value>(line).ok()? else {
        return None;
    };
    let id = obj.remove("id").filter(|id| !id.is_null());
    let params = obj.remove("params").unwrap_or(Value::Null);
    if let Some(Value::String(method)) = obj.remove("method") {
        return Some(match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        });
    }
    let id = id?;
    if let Some(error) = obj.remove("error") {
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(-32603);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        return Some(Incoming::Response {
            id,
            outcome: Err((code, message)),
        });
    }
    let result = obj.remove("result")?;
    Some(Incoming::Response {
        id,
        outcome: Ok(result),
    })
}

fn envelope(fields: [(&str, Value); 2]) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("jsonrpc".into(), json!("2.0"));
    for (key, value) in fields {
        obj.insert(key.into(), value);
    }
    Value::Object(obj)
}

pub(super) fn request_msg(id: u64, method: &str, params: Value) -> Value {
    let mut msg = notification_msg(method, params);
    msg["id"] = json!(id);
    msg
}

pub(super) fn notification_msg(method: &str, params: Value) -> Value {
    envelope([("method", json!(method)), ("params", params)])
}

pub(super) fn result_msg(id: &Value, result: Value) -> Value {
    envelope([("id", id.clone()), ("result", result)])
}

pub(super) fn error_msg(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}
