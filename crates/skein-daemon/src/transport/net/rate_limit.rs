//! A per-source-address failure limiter for the network listener (#979).
//!
//! The `/ws` upgrade checks a bearer token with a sqlite lookup and `/pair`
//! redeems a pairing code; a flood of bad attempts from one peer must not keep
//! the daemon's shared sqlite handle busy. The listener asks [`RateLimiter::check`]
//! BEFORE any lookup and answers a blocked address without touching the db.
//!
//! Rules:
//! - The key is the address without the port. IPv6 keys by its /64 prefix (one
//!   peer rotates freely inside its /64); an IPv4-mapped IPv6 address keys as
//!   that IPv4 address.
//! - Each consecutive failure locks the address out for
//!   `base_delay * 2^(failures - 1)`, capped at `max_delay`.
//! - A check while locked out is NOT a failure and does not extend the
//!   lockout: a legitimate client's retry loop cannot lock itself out for good,
//!   and an attacker gets exactly one real attempt per window.
//! - A success forgets the address. An entry quiet for `forget_after` is
//!   forgotten too (pruned lazily by the mutating calls, no background task).
//! - At most `max_tracked` entries: a full map prunes the forgettable ones,
//!   then evicts the entry whose lockout ends soonest.
//!
//! No clock inside: every method takes `now`.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::NetLimits;

#[cfg(test)]
mod tests;

/// What an address is tracked by: an IPv4 address, or an IPv6 /64 prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    V4(u32),
    V6Prefix(u64),
}

/// The tracking key of a source address (port already dropped).
pub fn key_of(ip: IpAddr) -> Key {
    match ip {
        IpAddr::V4(v4) => Key::V4(u32::from(v4)),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => Key::V4(u32::from(v4)),
            None => Key::V6Prefix(prefix64(v6)),
        },
    }
}

fn prefix64(v6: Ipv6Addr) -> u64 {
    // The upper 64 bits of a 128-bit value always fit.
    u64::try_from(u128::from(v6) >> 64).unwrap_or(u64::MAX)
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    failures: u32,
    last_failure: Instant,
    locked_until: Instant,
}

/// The limiter; share it behind an `Arc`.
#[derive(Debug)]
pub struct RateLimiter {
    base_delay: Duration,
    max_delay: Duration,
    forget_after: Duration,
    max_tracked: usize,
    entries: Mutex<HashMap<Key, Entry>>,
}

impl RateLimiter {
    pub fn new(limits: &NetLimits) -> Self {
        Self {
            base_delay: limits.rate_base_delay,
            max_delay: limits.rate_max_delay,
            forget_after: limits.rate_forget_after,
            max_tracked: limits.rate_max_tracked.max(1),
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// `Err(remaining)` while `ip` is locked out (never zero), else `Ok`.
    /// Never changes any state.
    pub fn check(&self, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        let entries = self.entries.lock();
        match entries.get(&key_of(ip)) {
            Some(e) if now < e.locked_until => Err(e.locked_until - now),
            _ => Ok(()),
        }
    }

    /// Count one failed attempt and lock the address out.
    pub fn record_failure(&self, ip: IpAddr, now: Instant) {
        let key = key_of(ip);
        let mut entries = self.entries.lock();
        let previous = entries
            .get(&key)
            .copied()
            .filter(|e| !self.forgettable(e, now));
        if previous.is_none() {
            entries.remove(&key);
            if entries.len() >= self.max_tracked {
                self.prune(&mut entries, now);
            }
            while entries.len() >= self.max_tracked {
                let soonest = entries
                    .iter()
                    .min_by_key(|(_, e)| e.locked_until)
                    .map(|(k, _)| *k);
                match soonest {
                    Some(k) => entries.remove(&k),
                    None => break,
                };
            }
        }
        let failures = previous.map_or(1, |e| e.failures.saturating_add(1));
        entries.insert(
            key,
            Entry {
                failures,
                last_failure: now,
                locked_until: now.checked_add(self.delay(failures)).unwrap_or(now),
            },
        );
    }

    /// Forget the address.
    pub fn record_success(&self, ip: IpAddr) {
        self.entries.lock().remove(&key_of(ip));
    }

    /// Entries held right now.
    #[allow(dead_code)] // only the tests count entries
    pub fn len(&self) -> usize {
        self.entries.lock().len()
    }

    fn delay(&self, failures: u32) -> Duration {
        let exp = failures.saturating_sub(1).min(31);
        self.base_delay
            .saturating_mul(1u32 << exp)
            .min(self.max_delay)
    }

    /// Quiet for `forget_after` and no longer locked out.
    fn forgettable(&self, e: &Entry, now: Instant) -> bool {
        now >= e.locked_until && now.saturating_duration_since(e.last_failure) >= self.forget_after
    }

    fn prune(&self, entries: &mut HashMap<Key, Entry>, now: Instant) {
        entries.retain(|_, e| !self.forgettable(e, now));
    }
}
