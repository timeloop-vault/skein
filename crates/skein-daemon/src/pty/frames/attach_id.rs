//! Viewer attach ids (#902): one allocator for the whole process, so an id
//! names one viewer of one PTY and a late detach from a previous PTY of the
//! same harness can never match a viewer of the current one.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seed used when the clock reads before the epoch; nonzero so 0 never
/// names a viewer.
const FALLBACK_SEED: u64 = 1 << 20;

static NEXT: OnceLock<AtomicU64> = OnceLock::new();

/// The first id of a process started at `unix_secs`. A webview can outlive a
/// skeind restart, so ids of an earlier process must not collide with these:
/// the seed grows by 2^20 ids per second of wall clock. The webview holds the
/// id as a JS number, so every id must stay below 2^53; `secs << 20` is about
/// 1.9e15 today, under 9.0e15.
pub(super) fn seed_for(unix_secs: Option<u64>) -> u64 {
    match unix_secs {
        Some(secs) if secs > 0 => secs << 20,
        _ => FALLBACK_SEED,
    }
}

/// A fresh attach id: unique across every hub in the process, strictly
/// increasing, never 0.
pub(crate) fn next_attach_id() -> u64 {
    NEXT.get_or_init(|| {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs());
        AtomicU64::new(seed_for(secs))
    })
    .fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_is_never_zero() {
        assert_ne!(seed_for(None), 0);
        assert_ne!(seed_for(Some(0)), 0);
    }

    #[test]
    fn the_seed_grows_with_the_clock() {
        assert!(seed_for(Some(1_000)) < seed_for(Some(1_001)));
        assert!(seed_for(Some(1_700_000_000)) < seed_for(Some(1_700_000_001)));
    }

    #[test]
    fn the_seed_in_the_year_2200_is_still_a_safe_js_integer() {
        // 2200-01-01T00:00:00Z
        let secs = 7_258_118_400;
        assert!(seed_for(Some(secs)) < 1 << 53);
    }

    #[test]
    fn attach_ids_strictly_increase() {
        let a = next_attach_id();
        let b = next_attach_id();
        assert!(a > 0 && a < b, "{a} {b}");
    }
}
