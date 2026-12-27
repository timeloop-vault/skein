//! Which lane may try next, and when. Pure.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use tokio::time::Instant;

/// Lanes of one daemon that may attempt at once.
pub(super) const MAX_IN_FLIGHT: usize = 8;

/// (destination daemon, recipient as given).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct LaneKey {
    pub daemon_id: String,
    pub to_id: String,
}

#[derive(Debug, Default)]
struct Lane {
    /// The id of the message being attempted.
    in_flight: Option<String>,
    failures: usize,
    /// Set while the head waits out its backoff.
    retry_at: Option<Instant>,
    /// When it last started, so lanes past the limit take turns.
    turn: u64,
}

#[derive(Debug, Default)]
pub(super) struct Lanes {
    by_key: HashMap<LaneKey, Lane>,
    /// Live signals seen per daemon.
    signals: HashMap<String, u64>,
    turns: u64,
}

impl Lanes {
    /// A live signal: the daemon's lanes start over.
    pub fn wake(&mut self, daemon_id: &str) {
        *self.signals.entry(daemon_id.to_owned()).or_default() += 1;
        for (key, lane) in &mut self.by_key {
            if key.daemon_id == daemon_id {
                lane.failures = 0;
                lane.retry_at = None;
            }
        }
    }

    fn free_slots(&self, daemon_id: &str) -> usize {
        let busy = self
            .by_key
            .iter()
            .filter(|(key, lane)| lane.in_flight.is_some() && key.daemon_id == daemon_id)
            .count();
        MAX_IN_FLIGHT.saturating_sub(busy)
    }

    /// Whether the lane may start now, leaving its backoff aside.
    pub fn is_free(&self, key: &LaneKey) -> bool {
        self.by_key
            .get(key)
            .is_none_or(|lane| lane.in_flight.is_none())
            && self.free_slots(&key.daemon_id) > 0
    }

    /// The lanes to start, out of all recipients of `daemon_id` that have
    /// queued mail. Forgets the idle lanes that have none.
    pub fn pick(&mut self, daemon_id: &str, queued: &[String]) -> Vec<LaneKey> {
        self.by_key.retain(|key, lane| {
            lane.in_flight.is_some() || key.daemon_id != daemon_id || queued.contains(&key.to_id)
        });
        let mut ready: Vec<(u64, LaneKey)> = queued
            .iter()
            .filter_map(|to_id| {
                let key = LaneKey {
                    daemon_id: daemon_id.to_owned(),
                    to_id: to_id.clone(),
                };
                match self.by_key.get(&key) {
                    None => Some((0, key)),
                    Some(lane) if lane.in_flight.is_none() && lane.retry_at.is_none() => {
                        Some((lane.turn, key))
                    }
                    Some(_) => None,
                }
            })
            .collect();
        ready.sort_by_key(|(turn, _)| *turn);
        ready.truncate(self.free_slots(daemon_id));
        ready.into_iter().map(|(_, key)| key).collect()
    }

    /// Takes the lane. The result goes back to [`Self::finish`].
    pub fn start(&mut self, key: &LaneKey, message_id: &str) -> u64 {
        self.turns += 1;
        let lane = self.by_key.entry(key.clone()).or_default();
        lane.in_flight = Some(message_id.to_owned());
        lane.retry_at = None;
        lane.turn = self.turns;
        self.signals.get(&key.daemon_id).copied().unwrap_or(0)
    }

    /// Releases the lane. `moved`: the head left the queue. A head that stays
    /// waits, unless a live signal came during the attempt (it may answer
    /// differently now) or the link is down (the next signal wakes it).
    pub fn finish(
        &mut self,
        key: &LaneKey,
        started: u64,
        moved: bool,
        live: bool,
        now: Instant,
        backoff: &[Duration],
    ) {
        let signalled = self.signals.get(&key.daemon_id).copied().unwrap_or(0) != started;
        let Some(lane) = self.by_key.get_mut(key) else {
            return;
        };
        lane.in_flight = None;
        if moved || signalled {
            lane.failures = 0;
        } else if live {
            let wait = backoff
                .get(lane.failures)
                .or(backoff.last())
                .copied()
                .unwrap_or(Duration::from_secs(30));
            lane.failures = lane.failures.saturating_add(1);
            lane.retry_at = Some(now + wait);
        }
    }

    /// The head of the lane left the queue: what is behind it starts over.
    pub fn reset(&mut self, key: &LaneKey) {
        if let Some(lane) = self.by_key.get_mut(key) {
            lane.failures = 0;
            lane.retry_at = None;
        }
    }

    /// The messages being attempted.
    pub fn in_flight(&self) -> HashSet<String> {
        self.by_key
            .values()
            .filter_map(|lane| lane.in_flight.clone())
            .collect()
    }

    /// Ends the waits that are over and names their daemons.
    pub fn expire(&mut self, now: Instant) -> Vec<String> {
        let mut daemons = Vec::new();
        for (key, lane) in &mut self.by_key {
            if lane.retry_at.is_some_and(|at| at <= now) {
                lane.retry_at = None;
                if !daemons.contains(&key.daemon_id) {
                    daemons.push(key.daemon_id.clone());
                }
            }
        }
        daemons
    }

    pub fn next_retry(&self) -> Option<Instant> {
        self.by_key.values().filter_map(|lane| lane.retry_at).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];

    fn key(to: &str) -> LaneKey {
        LaneKey {
            daemon_id: "d".into(),
            to_id: to.into(),
        }
    }

    fn fail(lanes: &mut Lanes, now: Instant, live: bool) -> Option<Duration> {
        let started = lanes.start(&key("a"), "m");
        lanes.finish(&key("a"), started, false, live, now, &BACKOFF);
        lanes.next_retry().map(|at| at - now)
    }

    #[test]
    fn the_wait_grows_repeats_and_restarts() {
        let mut lanes = Lanes::default();
        let now = Instant::now();
        let secs = |s| Some(Duration::from_secs(s));
        assert_eq!(fail(&mut lanes, now, true), secs(1));
        assert_eq!(fail(&mut lanes, now, true), secs(5));
        assert_eq!(fail(&mut lanes, now, true), secs(5));
        assert_eq!(lanes.pick("d", &["a".into()]), Vec::<LaneKey>::new());
        lanes.wake("d");
        assert_eq!(lanes.next_retry(), None);
        assert_eq!(fail(&mut lanes, now, true), secs(1));
        assert_eq!(lanes.expire(now + Duration::from_secs(1)), ["d"]);
        assert_eq!(lanes.pick("d", &["a".into()]), [key("a")]);
        // Offline: no timer.
        assert_eq!(fail(&mut lanes, now, false), None);
    }

    #[test]
    fn a_signal_during_an_attempt_skips_the_wait() {
        let mut lanes = Lanes::default();
        let started = lanes.start(&key("a"), "m");
        lanes.wake("d");
        lanes.finish(&key("a"), started, false, true, Instant::now(), &BACKOFF);
        assert_eq!(lanes.next_retry(), None);
        assert_eq!(lanes.pick("d", &["a".into()]), [key("a")]);
    }

    #[test]
    fn lanes_past_the_limit_take_turns() {
        let mut lanes = Lanes::default();
        let queued: Vec<String> = (0..=MAX_IN_FLIGHT).map(|n| format!("l{n}")).collect();
        let first = lanes.pick("d", &queued);
        assert_eq!(first.len(), MAX_IN_FLIGHT);
        let started: Vec<u64> = first.iter().map(|k| lanes.start(k, "m")).collect();
        assert!(!lanes.is_free(&key("other")));
        assert_eq!(lanes.pick("d", &queued), Vec::<LaneKey>::new());
        lanes.finish(&first[0], started[0], true, true, Instant::now(), &BACKOFF);
        assert_eq!(lanes.pick("d", &queued), [key("l8")]);
    }
}
