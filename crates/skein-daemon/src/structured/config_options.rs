//! The adapter's `configOptions` array to [`ConfigOption`]s (#947): one parser
//! for the `config_option_update` update, the `session/new` and
//! `session/resume` replies and the `session/set_config_option` reply.
//!
//! Lenient and never failing: an entry that does not fit (not a select, a
//! grouped or malformed `options` list, a missing or non-string current
//! value) is skipped. The `agent` entry is dropped too: the harness record
//! owns the agent, so it is not a session option.

use serde_json::Value;
use skein_proto::harness_update::{ConfigOption, ConfigOptionValue};

/// The id of the entry the harness record owns.
const AGENT_ID: &str = "agent";

/// The usable entries of `raw`'s `configOptions`; `None` when `raw` has no
/// such array. Reads `id`/`configId` and `currentValue`/`current_value`.
#[must_use]
pub(crate) fn parse_config_options(raw: &Value) -> Option<Vec<ConfigOption>> {
    let entries = raw.get("configOptions")?.as_array()?;
    Some(entries.iter().filter_map(entry).collect())
}

/// Records that the `mode` entry now holds `mode`: the session was switched
/// after the list was read, and the adapter need not announce that.
pub(crate) fn set_mode_current(options: &mut [ConfigOption], mode: &str) {
    if let Some(entry) = options.iter_mut().find(|o| o.id == "mode") {
        mode.clone_into(&mut entry.current_value);
    }
}

fn str_of<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(k).and_then(Value::as_str))
}

fn entry(v: &Value) -> Option<ConfigOption> {
    if v.get("type").is_some_and(|t| t.as_str() != Some("select")) {
        return None;
    }
    let id = str_of(v, &["id", "configId"])?;
    if id == AGENT_ID {
        return None;
    }
    let options = v
        .get("options")?
        .as_array()?
        .iter()
        .map(value)
        .collect::<Option<Vec<_>>>()?;
    Some(ConfigOption {
        id: id.to_owned(),
        name: str_of(v, &["name"])?.to_owned(),
        description: str_of(v, &["description"]).map(str::to_owned),
        category: str_of(v, &["category"]).map(str::to_owned),
        current_value: str_of(v, &["currentValue", "current_value"])?.to_owned(),
        options,
    })
}

fn value(v: &Value) -> Option<ConfigOptionValue> {
    Some(ConfigOptionValue {
        value: str_of(v, &["value"])?.to_owned(),
        name: str_of(v, &["name"])?.to_owned(),
        description: str_of(v, &["description"]).map(str::to_owned),
    })
}

#[cfg(test)]
#[path = "config_options_tests.rs"]
mod tests;
