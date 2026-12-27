//! Clickable links to a room or a harness (#812), built with the running
//! build's deep-link scheme (`skein`, `skein-dev`, `skein-local`).
//!
//! Shapes: `<scheme>://room/<roomId>?daemon=<daemonId>` and
//! `<scheme>://room/<roomId>?daemon=<daemonId>&harness=<harnessId>`. The
//! daemon id is always present (D19, #986). Ids are minted in
//! `[A-Za-z0-9_-]`; anything else is percent-encoded and the app's parser
//! will refuse it, which is the safe direction.

use std::fmt::Write as _;

use super::state::AgentApiState;

/// Everything outside `[A-Za-z0-9_-]` becomes `%XX`.
fn encode(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The link to a room.
pub fn room_url(scheme: &str, daemon_id: &str, room_id: &str) -> String {
    format!(
        "{scheme}://room/{}?daemon={}",
        encode(room_id),
        encode(daemon_id)
    )
}

/// The link to one harness of a room.
pub fn harness_url(scheme: &str, daemon_id: &str, room_id: &str, harness_id: &str) -> String {
    format!(
        "{}&harness={}",
        room_url(scheme, daemon_id, room_id),
        encode(harness_id)
    )
}

impl AgentApiState {
    /// The room's link, or `None` when no scheme is configured.
    pub fn room_link(&self, room_id: &str) -> Option<String> {
        self.link_scheme
            .as_deref()
            .map(|s| room_url(s, &self.daemon_id, room_id))
    }

    /// The link to a linked daemon's room, by its bare id.
    pub fn peer_room_link(&self, daemon_id: &str, room_id: &str) -> Option<String> {
        self.link_scheme
            .as_deref()
            .map(|s| room_url(s, daemon_id, room_id))
    }

    /// The link to a harness of a linked daemon, by its bare ids.
    pub fn peer_harness_link(
        &self,
        daemon_id: &str,
        room_id: &str,
        harness_id: &str,
    ) -> Option<String> {
        self.link_scheme
            .as_deref()
            .map(|s| harness_url(s, daemon_id, room_id, harness_id))
    }

    /// The harness's link, or `None` when no scheme is configured.
    pub fn harness_link(&self, room_id: &str, harness_id: &str) -> Option<String> {
        self.link_scheme
            .as_deref()
            .map(|s| harness_url(s, &self.daemon_id, room_id, harness_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_link_has_the_scheme_id_and_daemon() {
        assert_eq!(
            room_url("skein-dev", "d-1", "r-1_a"),
            "skein-dev://room/r-1_a?daemon=d-1"
        );
    }

    #[test]
    fn harness_link_names_the_harness_after_the_daemon() {
        assert_eq!(
            harness_url("skein", "d-1", "r1", "h-2"),
            "skein://room/r1?daemon=d-1&harness=h-2"
        );
    }

    #[test]
    fn unsafe_characters_are_percent_encoded() {
        assert_eq!(
            harness_url("skein", "d x/y", "a b/c", "d&e=f"),
            "skein://room/a%20b%2Fc?daemon=d%20x%2Fy&harness=d%26e%3Df"
        );
    }

    #[test]
    fn dot_and_tilde_are_encoded() {
        assert_eq!(
            room_url("skein", "d.1~", "a.b~c"),
            "skein://room/a%2Eb%7Ec?daemon=d%2E1%7E"
        );
    }
}
