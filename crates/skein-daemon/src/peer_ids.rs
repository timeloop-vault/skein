//! The ids an agent or a linked daemon names things by
//! (docs/skeind-p3b-design.md, "Ids for agents"): a bare id is local,
//! `<daemonId>/<id>` is on that daemon. Pure functions.

use uuid::Uuid;

#[cfg(test)]
mod tests;

const INVALID_ID: &str = "invalid_id";

/// Where an agent's `to`, `room` or `harness` argument points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// This daemon's; the id is unchanged and not validated.
    Local(String),
    /// A linked daemon's: both ids are well formed.
    Foreign { daemon_id: String, id: String },
}

impl Target {
    /// Splits `arg` at the first `/`. The own daemon id qualified is local.
    ///
    /// # Errors
    /// `invalid_id`: the daemon part is no UUID, or a foreign id has not the
    /// local form of a room or harness id.
    pub fn parse(arg: &str, own_daemon_id: &str) -> Result<Self, String> {
        let Some((daemon, id)) = arg.split_once('/') else {
            return Ok(Self::Local(arg.to_owned()));
        };
        let daemon_id = canonical_daemon_id(daemon)?;
        if canonical_daemon_id(own_daemon_id).is_ok_and(|own| own == daemon_id) {
            return Ok(Self::Local(id.to_owned()));
        }
        if !is_room_id(id) && !is_harness_id(id) {
            return Err(INVALID_ID.to_owned());
        }
        Ok(Self::Foreign {
            daemon_id,
            id: id.to_owned(),
        })
    }
}

/// A daemon id in canonical lowercase hyphenated form.
///
/// # Errors
/// `invalid_id`: not a UUID.
pub fn canonical_daemon_id(id: &str) -> Result<String, String> {
    Uuid::parse_str(id)
        .map(|u| u.to_string())
        .map_err(|_| INVALID_ID.to_owned())
}

/// `prefix` and 1 to 5 characters of `0-9a-z`.
fn has_local_form(id: &str, prefix: char) -> bool {
    id.strip_prefix(prefix).is_some_and(|rest| {
        (1..=5).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    })
}

/// `s` and 1 to 5 characters of `0-9a-z`.
#[must_use]
pub fn is_room_id(id: &str) -> bool {
    has_local_form(id, 's')
}

/// `h` and 1 to 5 characters of `0-9a-z`.
#[must_use]
pub fn is_harness_id(id: &str) -> bool {
    has_local_form(id, 'h')
}

/// A UUID in canonical lowercase hyphenated form exactly, so one UUID cannot
/// be two keys.
#[must_use]
pub fn is_message_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
}

/// `<daemonId>/<id>`, how a foreign id is shown.
#[must_use]
pub fn qualify(daemon_id: &str, id: &str) -> String {
    format!("{daemon_id}/{id}")
}
