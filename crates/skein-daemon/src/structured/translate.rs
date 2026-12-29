//! ACP `session/update` to [`HarnessUpdate`] (#938): the per-kind (claude
//! adapter) translator into the kind-neutral type. What `_meta.claudeCode`
//! means is known here and nowhere in `skein-proto`.
//!
//! Pure, and it never fails: anything that does not parse becomes
//! `Unknown { tag, raw }`, and a nested shape it does not know becomes the
//! `Unknown { raw }` variant of `ContentBlock` or `ToolCallContent`. A
//! `plan` entry with an unrecognised enum value makes the whole update
//! `Unknown`; an unrecognised tool `kind` or `status` falls back to its
//! default (`other` / `pending`) on a `tool_call` and to absent on a
//! `tool_call_update`.
//!
//! Modelled: `user_message_chunk`, `agent_message_chunk`,
//! `agent_thought_chunk`, `tool_call`, `tool_call_update`, `plan`,
//! `available_commands_update`, `current_mode_update`, `config_option_update`
//! (entries that do not fit are left out, see `config_options`; no
//! `configOptions` array at all is `Unknown`), `usage_update`.
//! Passed through raw, not modelled yet: `plan_update`, `plan_removed`,
//! `session_info_update`, `notice`,
//! `compaction_update`, `compaction_summary_chunk`, `subagent_update`,
//! `session_message`, `session_message_chunk`, and every other tag.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use skein_proto::harness_update::{
    AvailableCommand, ContentBlock, Cost, HarnessUpdate, MessageChunk, PlanEntry, ToolCall,
    ToolCallContent, ToolCallLocation, ToolCallUpdate,
};

use crate::acp::update_parent_tool_use_id;
use crate::prompt_delivery::images::decoded_len;
use crate::structured::config_options::parse_config_options;

#[cfg(test)]
#[path = "translate_tests.rs"]
mod tests;

/// The update for one raw ACP `session/update` (`tag` is its
/// `sessionUpdate`).
#[must_use]
pub fn translate(tag: &str, update: &Value) -> HarnessUpdate {
    modelled(tag, update).unwrap_or_else(|| HarnessUpdate::Unknown {
        tag: tag.to_owned(),
        raw: update.clone(),
    })
}

fn modelled(tag: &str, update: &Value) -> Option<HarnessUpdate> {
    Some(match tag {
        "user_message_chunk" => HarnessUpdate::UserMessageChunk(user_chunk(update)?),
        "agent_message_chunk" => HarnessUpdate::AgentMessageChunk(chunk(update)?),
        "agent_thought_chunk" => HarnessUpdate::AgentThoughtChunk(chunk(update)?),
        "tool_call" => HarnessUpdate::ToolCall(tool_call(update)?),
        "tool_call_update" => HarnessUpdate::ToolCallUpdate(tool_call_update(update)?),
        "plan" => HarnessUpdate::Plan {
            entries: parse::<WirePlan>(update)?.entries,
        },
        "available_commands_update" => HarnessUpdate::AvailableCommandsUpdate {
            available_commands: parse::<WireCommands>(update)?
                .available_commands
                .into_iter()
                .map(|c| AvailableCommand {
                    name: c.name,
                    description: c.description,
                    input_hint: c.input.and_then(|i| i.hint),
                })
                .collect(),
        },
        "current_mode_update" => HarnessUpdate::CurrentModeUpdate {
            current_mode_id: parse::<WireMode>(update)?.current_mode_id,
        },
        "config_option_update" => HarnessUpdate::ConfigOptionUpdate {
            // An empty list would blank the pickers: left as `Unknown`.
            config_options: parse_config_options(update).filter(|l| !l.is_empty())?,
        },
        "usage_update" => {
            let u = parse::<WireUsage>(update)?;
            HarnessUpdate::UsageUpdate {
                used: u.used,
                size: u.size,
                cost: u.cost,
            }
        }
        _ => return None,
    })
}

/// The fields beside `sessionUpdate`, read leniently: unknown fields are
/// ignored.
fn parse<T: DeserializeOwned>(update: &Value) -> Option<T> {
    T::deserialize(update).ok()
}

#[derive(Deserialize)]
struct WirePlan {
    entries: Vec<PlanEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireCommands {
    available_commands: Vec<WireCommand>,
}

#[derive(Deserialize)]
struct WireCommand {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    input: Option<WireCommandInput>,
}

#[derive(Deserialize)]
struct WireCommandInput {
    #[serde(default)]
    hint: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireMode {
    current_mode_id: String,
}

#[derive(Deserialize)]
struct WireUsage {
    used: u64,
    size: u64,
    #[serde(default)]
    cost: Option<Cost>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireChunk {
    content: Value,
    #[serde(default)]
    message_id: Option<String>,
}

/// One struct for `tool_call` and `tool_call_update`: a call announces the
/// same fields an update changes, and only the required ones differ.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireTool {
    tool_call_id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    content: Option<Vec<Value>>,
    #[serde(default)]
    locations: Option<Vec<ToolCallLocation>>,
    #[serde(default)]
    raw_input: Option<Value>,
    #[serde(default)]
    raw_output: Option<Value>,
}

fn chunk(update: &Value) -> Option<MessageChunk> {
    let wire = parse::<WireChunk>(update)?;
    Some(MessageChunk {
        content: content_block(&wire.content),
        message_id: wire.message_id,
        parent_tool_call_id: parent(update),
    })
}

/// A user's chunk. A resume replays their images in full, so the data is
/// dropped here, before the capped update log (#1170).
fn user_chunk(update: &Value) -> Option<MessageChunk> {
    let mut chunk = chunk(update)?;
    if let ContentBlock::Image { data, size, .. } = &mut chunk.content
        && !data.is_empty()
    {
        *size = Some(decoded_len(data));
        *data = String::new();
    }
    Some(chunk)
}

fn tool_call(update: &Value) -> Option<ToolCall> {
    let w = parse::<WireTool>(update)?;
    Some(ToolCall {
        tool_call_id: w.tool_call_id,
        title: w.title.unwrap_or_default(),
        name: w.name,
        kind: word(w.kind.as_deref()).unwrap_or_default(),
        status: word(w.status.as_deref()).unwrap_or_default(),
        content: w.content.as_deref().map(tool_contents).unwrap_or_default(),
        locations: w.locations.unwrap_or_default(),
        raw_input: w.raw_input,
        raw_output: w.raw_output,
        parent_tool_call_id: parent(update),
        meta: meta(update),
    })
}

fn tool_call_update(update: &Value) -> Option<ToolCallUpdate> {
    let w = parse::<WireTool>(update)?;
    Some(ToolCallUpdate {
        tool_call_id: w.tool_call_id,
        title: w.title,
        name: w.name,
        kind: word(w.kind.as_deref()),
        status: word(w.status.as_deref()),
        content: w.content.as_deref().map(tool_contents),
        locations: w.locations,
        raw_input: w.raw_input,
        raw_output: w.raw_output,
        parent_tool_call_id: parent(update),
        meta: meta(update),
    })
}

/// A `snake_case` enum value, `None` when absent or not one of the enum's.
fn word<T: DeserializeOwned>(s: Option<&str>) -> Option<T> {
    serde_json::from_value(Value::String(s?.to_owned())).ok()
}

fn parent(update: &Value) -> Option<String> {
    update_parent_tool_use_id(update).map(str::to_owned)
}

/// The update's whole `_meta`, when it has one.
fn meta(update: &Value) -> Option<Value> {
    update.get("_meta").filter(|m| !m.is_null()).cloned()
}

fn content_block(v: &Value) -> ContentBlock {
    ContentBlock::deserialize(v).unwrap_or_else(|_| ContentBlock::Unknown { raw: v.clone() })
}

fn tool_contents(items: &[Value]) -> Vec<ToolCallContent> {
    items.iter().map(tool_content).collect()
}

fn tool_content(v: &Value) -> ToolCallContent {
    let unknown = || ToolCallContent::Unknown { raw: v.clone() };
    match v.get("type").and_then(Value::as_str) {
        // The nested block degrades on its own, not the whole item.
        Some("content") => {
            v.get("content")
                .map_or_else(unknown, |inner| ToolCallContent::Content {
                    content: content_block(inner),
                })
        }
        Some("diff" | "terminal") => ToolCallContent::deserialize(v).unwrap_or_else(|_| unknown()),
        _ => unknown(),
    }
}
