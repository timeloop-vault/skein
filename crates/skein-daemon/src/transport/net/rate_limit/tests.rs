use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use super::{Key, RateLimiter, key_of};
use crate::transport::net::NetLimits;

fn limiter(max_tracked: usize) -> RateLimiter {
    RateLimiter::new(&NetLimits {
        rate_max_tracked: max_tracked,
        ..NetLimits::default()
    })
}

fn v4(n: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(10, 0, 0, n))
}

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn first_failure_locks_for_the_base_delay() {
    let (l, t) = (limiter(8), Instant::now());
    assert!(l.check(v4(1), t).is_ok());
    l.record_failure(v4(1), t);
    assert_eq!(l.check(v4(1), t), Err(s(1)));
    let left = l.check(v4(1), t + Duration::from_millis(400)).unwrap_err();
    assert_eq!(left, Duration::from_millis(600));
    assert!(l.check(v4(1), t + s(1)).is_ok());
}

#[test]
fn delay_doubles_and_stops_at_the_cap() {
    let (l, mut t) = (limiter(8), Instant::now());
    let mut seen = Vec::new();
    for _ in 0..12 {
        l.record_failure(v4(1), t);
        let d = l.check(v4(1), t).unwrap_err();
        seen.push(d.as_secs());
        t += d;
    }
    assert_eq!(seen, [1, 2, 4, 8, 16, 32, 60, 60, 60, 60, 60, 60]);
}

#[test]
fn a_blocked_check_neither_counts_nor_extends() {
    let (l, t) = (limiter(8), Instant::now());
    l.record_failure(v4(1), t);
    for i in 0..5 {
        let _ = l.check(v4(1), t + Duration::from_millis(i * 100));
    }
    assert!(l.check(v4(1), t + s(1)).is_ok());
    l.record_failure(v4(1), t + s(1));
    // the second consecutive failure, not the seventh
    assert_eq!(l.check(v4(1), t + s(1)), Err(s(2)));
}

#[test]
fn success_resets_the_count() {
    let (l, t) = (limiter(8), Instant::now());
    l.record_failure(v4(1), t);
    l.record_failure(v4(1), t + s(1));
    l.record_success(v4(1));
    assert!(l.check(v4(1), t + s(1)).is_ok());
    assert_eq!(l.len(), 0);
    l.record_failure(v4(1), t + s(2));
    assert_eq!(l.check(v4(1), t + s(2)), Err(s(1)));
}

#[test]
fn quiet_entries_are_forgotten() {
    let (l, t) = (limiter(8), Instant::now());
    for i in 0..4 {
        l.record_failure(v4(1), t + s(i * 10));
    }
    let later = t + s(30) + Duration::from_secs(600);
    l.record_failure(v4(1), later);
    assert_eq!(l.check(v4(1), later), Err(s(1)));
}

#[test]
fn keys() {
    assert_ne!(key_of(v4(1)), key_of(v4(2)));
    let a: Ipv6Addr = "2001:db8:1:2:aaaa::1".parse().unwrap();
    let b: Ipv6Addr = "2001:db8:1:2:bbbb::2".parse().unwrap();
    let c: Ipv6Addr = "2001:db8:1:3::1".parse().unwrap();
    assert_eq!(key_of(a.into()), key_of(b.into()));
    assert_ne!(key_of(a.into()), key_of(c.into()));
    let mapped = Ipv4Addr::new(10, 0, 0, 7).to_ipv6_mapped();
    assert_eq!(key_of(mapped.into()), key_of(v4(7)));
    assert!(matches!(key_of(a.into()), Key::V6Prefix(_)));
}

#[test]
fn independent_addresses_and_shared_prefix() {
    let (l, t) = (limiter(8), Instant::now());
    l.record_failure(v4(1), t);
    assert!(l.check(v4(2), t).is_ok());
    let a: IpAddr = "2001:db8::1".parse().unwrap();
    let b: IpAddr = "2001:db8::ffff".parse().unwrap();
    l.record_failure(a, t);
    assert!(l.check(b, t).is_err());
}

#[test]
fn the_map_is_bounded_and_evicts_the_soonest_ending_lockout() {
    let (l, t) = (limiter(4), Instant::now());
    // addr 1 failed three times: the longest lockout; the others once each
    for _ in 0..3 {
        l.record_failure(v4(1), t);
    }
    l.record_failure(v4(2), t);
    l.record_failure(v4(3), t + Duration::from_millis(10));
    l.record_failure(v4(4), t + Duration::from_millis(20));
    assert_eq!(l.len(), 4);
    l.record_failure(v4(5), t + Duration::from_millis(30));
    assert_eq!(l.len(), 4);
    // v4(2) ended soonest and was evicted; v4(1) is still locked
    assert!(l.check(v4(2), t + Duration::from_millis(30)).is_ok());
    assert!(l.check(v4(1), t + Duration::from_millis(30)).is_err());
    assert!(l.check(v4(3), t + Duration::from_millis(30)).is_err());
}

#[test]
fn a_full_map_prunes_forgettable_entries_first() {
    let (l, t) = (limiter(2), Instant::now());
    l.record_failure(v4(1), t);
    l.record_failure(v4(2), t + s(700));
    l.record_failure(v4(3), t + s(701));
    assert_eq!(l.len(), 2);
    // v4(1) was forgettable and went; v4(2) survives
    assert!(l.check(v4(2), t + s(700)).is_err());
}

#[test]
fn extreme_counts_and_zero_base_do_not_panic() {
    let l = RateLimiter::new(&NetLimits {
        rate_base_delay: Duration::MAX,
        ..NetLimits::default()
    });
    let t = Instant::now();
    for _ in 0..100 {
        l.record_failure(v4(1), t);
    }
    assert!(l.check(v4(1), t).is_err());
    let z = RateLimiter::new(&NetLimits {
        rate_base_delay: Duration::ZERO,
        ..NetLimits::default()
    });
    z.record_failure(v4(1), t);
    assert!(z.check(v4(1), t).is_ok());
}
