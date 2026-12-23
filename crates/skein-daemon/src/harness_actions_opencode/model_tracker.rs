//! Which model and session a step belongs to (#342). A v1 `step-finish`
//! part (and a v2 `session.step.ended` frame) carries no model: it is on the
//! assistant message, seen earlier on the stream.

use std::collections::{HashMap, VecDeque};

use rusqlite::Connection;
use serde_json::Value;

/// Bound on remembered assistant messages; over it the oldest is forgotten.
pub(super) const MODEL_CAP: usize = 512;

/// The model and provider of one assistant message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ModelRef {
    pub model: Option<String>,
    pub provider: Option<String>,
}

/// Where a step came from: the three extra `turn_cost` keys.
#[derive(Debug, Default)]
pub(super) struct CostOrigin {
    pub session_id: Option<String>,
    pub model: ModelRef,
}

impl CostOrigin {
    pub(super) fn insert_into(&self, payload: &mut Value) {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("model".into(), self.model.model.clone().into());
            obj.insert("provider".into(), self.model.provider.clone().into());
            obj.insert("session_id".into(), self.session_id.clone().into());
        }
    }
}

/// Assistant message id → model, evicting the oldest.
#[derive(Debug, Default)]
pub struct ModelTracker {
    models: HashMap<String, ModelRef>,
    /// Message ids in insertion order, for eviction.
    order: VecDeque<String>,
}

impl ModelTracker {
    pub(super) fn insert(&mut self, message_id: &str, model: ModelRef) {
        if !self.models.contains_key(message_id) {
            while self.models.len() >= MODEL_CAP {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.models.remove(&oldest);
            }
            self.order.push_back(message_id.to_owned());
        }
        self.models.insert(message_id.to_owned(), model);
    }

    pub(super) fn get(&self, message_id: &str) -> Option<&ModelRef> {
        self.models.get(message_id)
    }

    pub(super) fn remove(&mut self, message_id: &str) -> Option<ModelRef> {
        let model = self.models.remove(message_id)?;
        self.order.retain(|id| id != message_id);
        Some(model)
    }

    /// Remember the model of a v1 assistant `message.updated`.
    pub(super) fn observe(&mut self, payload: &Value) {
        if payload.get("type").and_then(Value::as_str) != Some("message.updated") {
            return;
        }
        let Some(info) = payload.pointer("/properties/info") else {
            return;
        };
        if info.get("role").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        if let Some(id) = info.get("id").and_then(Value::as_str) {
            self.insert(id, model_of(info));
        }
    }

    /// Origin of a live v1 part, from its own `messageID` and `sessionID`.
    pub(super) fn origin_of(&self, part: &Value) -> CostOrigin {
        let field = |k: &str| part.get(k).and_then(Value::as_str);
        CostOrigin {
            session_id: field("sessionID").map(str::to_owned),
            model: field("messageID")
                .and_then(|id| self.get(id))
                .cloned()
                .unwrap_or_default(),
        }
    }
}

/// `modelID` / `providerID` of a v1 message object (live or stored).
fn model_of(message: &Value) -> ModelRef {
    let field = |k: &str| {
        message
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    ModelRef {
        model: field("modelID"),
        provider: field("providerID"),
    }
}

/// Models of a stored v1 session's messages, by message id. A read error
/// leaves them unknown.
pub(super) fn stored_models(conn: &Connection, session_id: &str) -> HashMap<String, ModelRef> {
    let read = || -> rusqlite::Result<HashMap<String, ModelRef>> {
        let mut stmt = conn.prepare("SELECT id, data FROM message WHERE session_id = ?1")?;
        let rows = stmt.query_map(rusqlite::params![session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        Ok(rows
            .filter_map(Result::ok)
            .filter_map(|(id, data)| {
                let value: Value = serde_json::from_str(&data).ok()?;
                Some((id, model_of(&value)))
            })
            .collect())
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests;
