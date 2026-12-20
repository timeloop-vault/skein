//! The preview tokens of the forwarder (#992): one unguessable token per
//! (daemon id, room id). In memory only, never logged, never `Debug`.

use std::collections::HashMap;

use parking_lot::Mutex;

#[derive(Default)]
struct Maps {
    by_token: HashMap<String, (String, String)>,
    by_pair: HashMap<(String, String), String>,
}

/// The token map. The token is the only thing a request names: the daemon
/// and the room come from here, never from the path or the query.
#[derive(Default)]
pub(crate) struct Tokens {
    maps: Mutex<Maps>,
}

impl Tokens {
    /// The pair's token, minted the first time; the same for as long as the
    /// process lives.
    pub(crate) fn mint(&self, daemon_id: &str, room_id: &str) -> String {
        let mut maps = self.maps.lock();
        let pair = (daemon_id.to_owned(), room_id.to_owned());
        if let Some(token) = maps.by_pair.get(&pair) {
            return token.clone();
        }
        // 256 bits, like the daemon's own preview tokens.
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        maps.by_token.insert(token.clone(), pair.clone());
        maps.by_pair.insert(pair, token.clone());
        token
    }

    /// The (daemon id, room id) a token was minted for.
    pub(crate) fn lookup(&self, token: &str) -> Option<(String, String)> {
        self.maps.lock().by_token.get(token).cloned()
    }

    /// Drops every token of `daemon_id`: its links stop answering.
    pub(crate) fn forget_daemon(&self, daemon_id: &str) {
        let mut maps = self.maps.lock();
        maps.by_token.retain(|_, (daemon, _)| daemon != daemon_id);
        maps.by_pair.retain(|(daemon, _), _| daemon != daemon_id);
    }
}
