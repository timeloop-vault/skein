//! Which rows a scope holds: the candidate `SELECT` the roll-up ranks, and the
//! SQL pieces that read a payload.

use rusqlite::Connection;
use rusqlite::types::Value;

use super::{err, prepare};
use crate::harness_actions_hermes::SOURCE as HERMES_SOURCE;

/// A row's family: 0 a Claude API response, 1 a Claude end-of-turn marker,
/// 2 an opencode / Hermes step, NULL anything else.
const FAMILY: &str = "CASE \
    WHEN kind = 'api_usage' THEN 0 \
    WHEN NOT json_valid(payload) THEN NULL \
    WHEN json_type(payload, '$.usage') IS NOT NULL THEN 1 \
    WHEN json_type(payload, '$.tokens') IS NOT NULL THEN 2 END";

/// What makes two rows of one family the same thing. A row with nothing to
/// tell it by is its own integer id, which never equals a text identity.
const IDENTITY: &str = "CASE \
    WHEN kind = 'api_usage' THEN coalesce(source, h.id) \
    WHEN NOT json_valid(payload) THEN h.id \
    WHEN json_type(payload, '$.usage') IS NOT NULL \
        THEN coalesce(json_extract(payload, '$.request_id'), source, h.id) \
    WHEN source = :hermes THEN h.id \
    ELSE coalesce(source, h.id) END";

/// Named parameters of a statement.
pub(super) type Params = Vec<(&'static str, Value)>;

const KINDS: &str = "kind IN ('api_usage', 'turn_cost')";

/// How far past a windowed query's bounds its candidates reach.
const MARGIN_MS: i64 = 86_400_000;

/// Whose rows.
pub(super) enum Scope<'a> {
    Harness(&'a str),
    /// A JSON array of room ids.
    Rooms(String),
    All,
}

impl<'a> Scope<'a> {
    pub(super) fn of(harness: Option<&'a str>, rooms: Option<&[String]>) -> Self {
        match (harness, rooms) {
            (Some(id), _) => Self::Harness(id),
            (None, Some(ids)) => Self::Rooms(room_array(ids)),
            (None, None) => Self::All,
        }
    }

    /// The scope as a filter on a table that has `harness_id` and `room_id`,
    /// with its parameter `:scope`.
    pub(super) fn filter(&self) -> (&'static str, Option<Value>) {
        match self {
            Self::Harness(id) => ("harness_id = :scope", Some(Value::Text((*id).to_owned()))),
            Self::Rooms(ids) => (
                "room_id IN (SELECT value FROM json_each(:scope))",
                Some(Value::Text(ids.clone())),
            ),
            Self::All => ("1", None),
        }
    }
}

fn room_array(ids: &[String]) -> String {
    serde_json::Value::from(ids).to_string()
}

/// Every room id in the table: one index seek per room.
pub(super) fn all_rooms(conn: &Connection) -> Result<String, String> {
    let sql = "WITH RECURSIVE r(id) AS ( \
        SELECT min(room_id) FROM harness_actions \
        UNION ALL \
        SELECT (SELECT min(room_id) FROM harness_actions WHERE room_id > r.id) \
        FROM r WHERE r.id IS NOT NULL) \
        SELECT id FROM r WHERE id IS NOT NULL";
    let mut stmt = prepare(conn, sql, &[])?;
    let ids = stmt
        .raw_query()
        .mapped(|r| r.get(0))
        .collect::<Result<Vec<String>, _>>()
        .map_err(err)?;
    Ok(room_array(&ids))
}

/// The `SELECT` of `(id, ts, fam, ident)` over the scope's usage rows, with
/// its parameters. `bounds` is the window's `(since, until)`.
pub(super) fn candidates(
    conn: &Connection,
    scope: &Scope<'_>,
    bounds: Option<(i64, i64)>,
) -> Result<(String, Params), String> {
    let select = format!(
        "SELECT h.id AS id, timestamp_ms AS ts, {FAMILY} AS fam, {IDENTITY} AS ident FROM "
    );
    let mut params = vec![(":hermes", Value::Text(HERMES_SOURCE.to_owned()))];
    let from = match scope {
        Scope::Harness(id) => {
            params.push((":scope", Value::Text((*id).to_owned())));
            // Without a window the (harness, kind) index is the narrower;
            // with one, (harness, timestamp).
            let index = if bounds.is_some() {
                "idx_harness_actions_harness"
            } else {
                "idx_harness_actions_harness_kind"
            };
            format!("harness_actions h INDEXED BY {index} WHERE harness_id = :scope AND {KINDS}")
        }
        Scope::Rooms(ids) => {
            params.push((":scope", Value::Text(ids.clone())));
            by_room()
        }
        // A window can seek room by room; without one, reading the table
        // once beats an index walk over every row.
        Scope::All if bounds.is_some() => {
            params.push((":scope", Value::Text(all_rooms(conn)?)));
            by_room()
        }
        Scope::All => format!("harness_actions h NOT INDEXED WHERE {KINDS}"),
    };
    let Some((since, until)) = bounds else {
        return Ok((format!("{select}{from}"), params));
    };
    // From 1 up, so the two halves never share a row.
    params.push((
        ":lo",
        Value::Integer(since.saturating_sub(MARGIN_MS).max(1)),
    ));
    params.push((":hi", Value::Integer(until.saturating_add(MARGIN_MS))));
    // An undated row whose dated twin is outside the margin belongs to the
    // twin's day, so it goes. A row id is never a twin's identity, so with no
    // other undated identity the dated rows are not read at all.
    let undated = format!("{select}{from} AND timestamp_ms <= 0");
    let far = format!(
        "{select}{from} AND timestamp_ms > 0 AND (timestamp_ms < :lo OR timestamp_ms >= :hi)"
    );
    let sql = format!(
        "{select}{from} AND timestamp_ms >= :lo AND timestamp_ms < :hi \
         UNION ALL SELECT * FROM ({undated}) AS u \
         WHERE typeof(u.ident) <> 'text' OR (u.fam, u.ident) NOT IN ( \
             SELECT fam, ident FROM ({far}) WHERE (fam, ident) IN ( \
                 SELECT fam, ident FROM ({undated}) WHERE typeof(ident) = 'text'))"
    );
    Ok((sql, params))
}

fn by_room() -> String {
    format!(
        "json_each(:scope) AS s CROSS JOIN harness_actions h \
         INDEXED BY idx_harness_actions_room_kind ON h.room_id = s.value WHERE {KINDS}"
    )
}

/// The most one token count can be, so no stored payload overflows a sum.
const MAX_COUNT: i64 = 1_000_000_000_000;

/// The integer at `path` of the payload `p` within `0..=MAX_COUNT`, else 0.
pub(super) fn count(path: &str) -> String {
    let n = format!("coalesce(CAST(json_extract(p, '{path}') AS INTEGER), 0)");
    format!("min(max({n}, 0), {MAX_COUNT})")
}
