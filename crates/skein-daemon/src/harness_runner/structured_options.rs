//! Session options a structured harness keeps across sessions (#963): a
//! confirmed pick of `model` or `effort` is saved on the harness record and set
//! again at every session start. A saved value the adapter does not accept is
//! dropped with a notice; it never fails the start.
//!
//! The adapter can report its launch defaults in an update of its own although
//! the session runs on what was just set, so the values it confirmed in this
//! session are laid over every update it sends ([`overlay_confirmed`]).
//!
//! The decisions are pure functions; the runner methods at the end are the
//! only part that touches the record.

use std::collections::BTreeMap;

use skein_proto::harness_update::{ConfigOption, HarnessUpdate};

use super::{HarnessRunner, RUNNER_ORIGIN};
use crate::acp::AcpError;
use crate::structured::agent_gone::is_agent_gone;

#[cfg(test)]
mod tests;

/// The options the record saves, in the order they are set again. Nothing
/// else is ever written to `Harness.session_options`.
pub(super) const SAVED_OPTION_IDS: [&str; 2] = ["model", "effort"];

/// What a session start does about one saved id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReapplyStep {
    /// Nothing is saved for it, or the session has no such option (the model
    /// in use may offer none): a saved value stays on the record.
    Skip,
    /// The session is already on the saved value.
    Keep,
    /// The session does not offer the saved value: forget it, send nothing.
    Drop { value: String },
    /// Ask the adapter for the saved value.
    Send { value: String },
}

/// What a session start does about `id`, given the latest option list.
pub(super) fn reapply_step(
    list: &[ConfigOption],
    saved: &BTreeMap<String, String>,
    id: &str,
) -> ReapplyStep {
    let Some(value) = saved.get(id).cloned() else {
        return ReapplyStep::Skip;
    };
    match list.iter().find(|o| o.id == id) {
        None => ReapplyStep::Skip,
        Some(o) if !o.options.iter().any(|v| v.value == value) => ReapplyStep::Drop { value },
        Some(o) if o.current_value == value => ReapplyStep::Keep,
        Some(_) => ReapplyStep::Send { value },
    }
}

/// What the adapter's answer to a re-applied value means.
#[derive(Debug)]
pub(super) struct Judged {
    /// The new latest list, when the reply carried one.
    pub(super) list: Option<Vec<ConfigOption>>,
    /// Forget the saved value.
    pub(super) drop: bool,
    /// The call failed without an answer about the value; it stays saved.
    pub(super) unanswered: Option<AcpError>,
}

/// Judge the reply to setting `id` to `value`.
pub(super) fn judge_reply(
    id: &str,
    value: &str,
    reply: Result<Option<Vec<ConfigOption>>, AcpError>,
) -> Judged {
    let mut judged = Judged {
        list: None,
        drop: false,
        unanswered: None,
    };
    match reply {
        Ok(Some(list)) if !list.is_empty() => {
            judged.drop = !list.iter().any(|o| o.id == id && o.current_value == value);
            judged.list = Some(list);
        }
        Ok(_) => {}
        // A gone agent (#1150) said nothing about the value.
        Err(e @ AcpError::Rpc { .. }) if !is_agent_gone(&e) => judged.drop = true,
        Err(other) => judged.unanswered = Some(other),
    }
    judged
}

/// A saved value a session start gave up on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DroppedOption {
    pub(super) config_id: &'static str,
    pub(super) value: String,
}

/// The outcome of [`reapply`].
#[derive(Debug)]
pub(super) struct Reapplied {
    /// The latest option list, for the session's first snapshot.
    pub(super) options: Vec<ConfigOption>,
    pub(super) dropped: Vec<DroppedOption>,
    /// The call that failed without an answer, which ended the re-apply; its
    /// value and every later one stay saved.
    pub(super) unanswered: Option<(&'static str, AcpError)>,
    /// The values the adapter confirmed in its replies; see
    /// [`overlay_confirmed`].
    pub(super) confirmed: BTreeMap<String, String>,
}

/// Set the saved values on a session that started with `initial`, through
/// `set` (`session/set_config_option`). The first unanswered call ends it: an
/// adapter that does not answer is sent nothing more, and the list the later
/// values would be judged against is stale.
pub(super) fn reapply(
    initial: Vec<ConfigOption>,
    saved: &BTreeMap<String, String>,
    mut set: impl FnMut(&str, &str) -> Result<Option<Vec<ConfigOption>>, AcpError>,
) -> Reapplied {
    let mut done = Reapplied {
        options: initial,
        dropped: Vec::new(),
        unanswered: None,
        confirmed: BTreeMap::new(),
    };
    // Whether `done.options` is a set reply rather than the start list.
    let mut replied = false;
    for config_id in SAVED_OPTION_IDS {
        match reapply_step(&done.options, saved, config_id) {
            ReapplyStep::Skip => {}
            ReapplyStep::Keep => {
                if replied && let Some(value) = saved.get(config_id) {
                    done.confirmed.insert(config_id.to_owned(), value.clone());
                }
            }
            ReapplyStep::Drop { value } => done.dropped.push(DroppedOption { config_id, value }),
            ReapplyStep::Send { value } => {
                let judged = judge_reply(config_id, &value, set(config_id, &value));
                // A reply with a list that did not drop the value shows it.
                if judged.list.is_some() && !judged.drop {
                    done.confirmed.insert(config_id.to_owned(), value.clone());
                }
                if let Some(list) = judged.list {
                    done.options = list;
                    replied = true;
                }
                if let Some(e) = judged.unanswered {
                    done.unanswered = Some((config_id, e));
                    break;
                }
                if judged.drop {
                    done.dropped.push(DroppedOption { config_id, value });
                }
            }
        }
    }
    done
}

/// Put each confirmed value back as the current one of its option. An option
/// that is not listed, or no longer offers that value, is left as sent.
pub(super) fn overlay_confirmed(
    options: &mut [ConfigOption],
    confirmed: &BTreeMap<String, String>,
) {
    for option in options {
        if let Some(value) = confirmed.get(&option.id)
            && option.options.iter().any(|v| &v.value == value)
        {
            option.current_value.clone_from(value);
        }
    }
}

/// [`overlay_confirmed`] on an update the adapter sent; only its option lists
/// change.
pub(super) fn overlay_update(update: &mut HarnessUpdate, confirmed: &BTreeMap<String, String>) {
    if let HarnessUpdate::ConfigOptionUpdate { config_options } = update {
        overlay_confirmed(config_options, confirmed);
    }
}

/// Note what the adapter's reply to a pick of `id` confirmed for it, a pick
/// back to the default included. The reply is the adapter's answer for every
/// option, so an id confirmed earlier follows it too: a model pick can change
/// the effort.
pub(super) fn note_confirmed(
    confirmed: &mut BTreeMap<String, String>,
    reply: &[ConfigOption],
    id: &str,
) {
    for (known, value) in confirmed.iter_mut() {
        if let Some(option) = reply.iter().find(|o| &o.id == known) {
            value.clone_from(&option.current_value);
        }
    }
    if SAVED_OPTION_IDS.contains(&id)
        && let Some(option) = reply.iter().find(|o| o.id == id)
    {
        confirmed.insert(id.to_owned(), option.current_value.clone());
    }
}

/// The values the saved ids had when a session started, before any re-apply:
/// what picking one of them again means "no preference".
pub(super) fn start_defaults(list: &[ConfigOption]) -> BTreeMap<String, String> {
    list.iter()
        .filter(|o| SAVED_OPTION_IDS.contains(&o.id.as_str()))
        .map(|o| (o.id.clone(), o.current_value.clone()))
        .collect()
}

/// What a confirmed pick does to the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SaveChange {
    Set(String),
    Remove,
}

/// The record change for a pick of `id`, from the adapter's reply list (not
/// the requested value). `None` when `id` is not saved or the list does not
/// have it.
pub(super) fn save_change(
    reply: &[ConfigOption],
    id: &str,
    defaults: &BTreeMap<String, String>,
) -> Option<SaveChange> {
    if !SAVED_OPTION_IDS.contains(&id) {
        return None;
    }
    let confirmed = &reply.iter().find(|o| o.id == id)?.current_value;
    Some(if defaults.get(id) == Some(confirmed) {
        SaveChange::Remove
    } else {
        SaveChange::Set(confirmed.clone())
    })
}

impl HarnessRunner {
    /// Remove the dropped values from the record, each only while it is still
    /// the one this start read (`saved`).
    pub(super) fn forget_dropped_options(
        &self,
        room_id: &str,
        id: &str,
        saved: &BTreeMap<String, String>,
        dropped: &[DroppedOption],
    ) {
        if dropped.is_empty() {
            return;
        }
        for d in dropped {
            tracing::info!(
                harness = id,
                config_id = d.config_id,
                "harness runner: dropped a saved session option"
            );
        }
        let result = self.store.edit_harness(RUNNER_ORIGIN, room_id, id, |h| {
            for d in dropped {
                if h.session_options.get(d.config_id) == saved.get(d.config_id) {
                    h.session_options.remove(d.config_id);
                }
            }
        });
        if let Err(e) = result {
            tracing::warn!(harness = id, error = %e, "harness runner: removing a saved session option failed");
        }
    }

    /// Record a confirmed pick. A failed write does not fail the pick.
    pub(super) fn save_session_option(
        &self,
        room_id: &str,
        id: &str,
        config_id: &str,
        change: SaveChange,
    ) {
        // The store writes only when the record differs afterwards.
        let result = self
            .store
            .edit_harness(RUNNER_ORIGIN, room_id, id, |h| match change {
                SaveChange::Set(value) => {
                    h.session_options.insert(config_id.to_owned(), value);
                }
                SaveChange::Remove => {
                    h.session_options.remove(config_id);
                }
            });
        if let Err(e) = result {
            tracing::warn!(harness = id, config_id, error = %e, "harness runner: saving a session option failed");
        }
    }
}
