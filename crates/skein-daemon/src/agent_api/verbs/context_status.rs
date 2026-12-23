//! `context_status` (#689): the calling harness's own context size next
//! to the limit the user configured.

use serde::Serialize;

use super::{VerbError, VerbResult, internal};
use crate::agent_api::auth::Caller;
use crate::context_limits::{LimitSource, resolve};
use crate::db::Database;
use crate::spawn_settings::SpawnSettings;

/// What `context_status` reports. `snake_case` like `StatusOut`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct ContextStatusOut {
    pub harness_id: String,
    /// The latest turn's context tokens; `None` when the harness has no
    /// turn cost row yet or its kind reports no context size.
    pub context_tokens: Option<u64>,
    /// The limit that applies to this harness: the first per-agent rule
    /// matching its agent, else `SpawnSettings.context_threshold`; `None`
    /// when neither is set.
    pub limit: Option<u64>,
    /// The harness's agent, `None` when it runs none.
    pub agent: Option<String>,
    /// `"default"` or `"pattern"`.
    pub limit_source: String,
    /// The glob of the rule that set the limit; `None` for `"default"`.
    pub matched_pattern: Option<String>,
    /// True only when both values are known and tokens reach the limit.
    pub over_limit: bool,
}

/// The calling harness's own latest-turn context size and the user's
/// limit. Takes no arguments and never answers for another harness:
/// the harness id is an unverified header hint, so it is checked
/// against the harnesses of the caller's own room first, and a miss is
/// [`VerbError::NotFound`] — indistinguishable from an id that exists
/// elsewhere, so the verb cannot probe other rooms.
///
/// `settings` is read by the caller from the live spawn settings.
pub fn context_status(
    db: &Database,
    caller: &Caller,
    settings: &SpawnSettings,
) -> VerbResult<ContextStatusOut> {
    let Some(harness_id) = caller.harness_id.as_deref() else {
        return Err(VerbError::Refused(
            "context_status needs X-Skein-Harness to say which harness is asking".into(),
        ));
    };
    let room = db
        .room_by_id(&caller.room_id)
        .map_err(internal)?
        .ok_or_else(|| VerbError::NotFound("no such room".into()))?;
    let Some(record) = room.harnesses.iter().find(|h| h.id == harness_id) else {
        return Err(VerbError::NotFound("no such harness in this room".into()));
    };
    let applied = resolve(
        record.agent.as_deref(),
        &settings.context_limits,
        settings.context_threshold,
    );
    let limit = applied.limit;
    let (limit_source, matched_pattern) = match applied.source {
        LimitSource::Default => ("default".to_owned(), None),
        LimitSource::Pattern(p) => ("pattern".to_owned(), Some(p)),
    };
    let context_tokens = crate::harness_log::context_tokens(db, &[harness_id.to_owned()])
        .map_err(internal)?
        .into_iter()
        .find(|(row, _)| row.harness_id == harness_id)
        .map(|(_, tokens)| tokens);
    let over_limit = matches!((context_tokens, limit), (Some(t), Some(l)) if t >= l);
    Ok(ContextStatusOut {
        harness_id: harness_id.to_owned(),
        context_tokens,
        limit,
        agent: record.agent.clone(),
        limit_source,
        matched_pattern,
        over_limit,
    })
}
