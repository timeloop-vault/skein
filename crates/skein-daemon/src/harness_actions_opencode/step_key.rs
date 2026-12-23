//! What a v1 `turn_cost` row and the step it came from have in common (#1117).

use serde_json::Value;

use super::model_tracker::CostOrigin;

/// The content of a step, for matching rows that carry no `source`: `reason`,
/// `tokens`, `cost` and `snapshot` of a `turn_cost` payload. Older rows lack
/// `model` / `provider` / `session_id`, so those are not compared. Build both
/// sides from a parsed serialized payload, so numbers have taken the same path.
pub(crate) fn step_key(payload: &Value) -> [Value; 4] {
    ["reason", "tokens", "cost", "snapshot"]
        .map(|field| payload.get(field).cloned().unwrap_or(Value::Null))
}

/// The session a `turn_cost` payload names, if it names one.
pub(crate) fn step_session(payload: &Value) -> Option<&str> {
    payload
        .get("session_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The key of a stored `part.data`, taken from the payload a `turn_cost` row
/// of it would hold. `None` for any other kind of part.
pub(crate) fn stored_step_key(part: &Value) -> Option<[Value; 4]> {
    let mut actions = Vec::new();
    super::extract_from_part(part, &CostOrigin::default(), &mut actions);
    let cost = actions
        .into_iter()
        .find(|a| a.kind == crate::db::action_kind::TURN_COST)?;
    serde_json::from_str(&cost.payload)
        .ok()
        .map(|p| step_key(&p))
}
