//! The unauthenticated places (#979): the total cap, the per-address share and
//! how both are given back.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Refused, Slot, Unauth};

type Taken = Result<Slot, Refused>;

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn take(u: &Arc<Unauth>, addr: &str, max: usize, per: usize) -> Taken {
    Slot::take(u, ip(addr), max, per)
}

fn is_address(r: &Taken) -> bool {
    matches!(r, Err(Refused::Address))
}

fn is_total(r: &Taken) -> bool {
    matches!(r, Err(Refused::Total))
}

fn total(u: &Unauth) -> usize {
    u.inner.lock().total
}

fn tracked(u: &Unauth) -> usize {
    u.inner.lock().per_address.len()
}

#[test]
fn one_address_takes_its_share_then_is_refused_and_another_address_still_gets_a_place() {
    let u = Arc::new(Unauth::default());
    let held: Vec<Taken> = (0..3).map(|_| take(&u, "10.0.0.1", 64, 3)).collect();
    assert!(held.iter().all(Result::is_ok));
    assert!(is_address(&take(&u, "10.0.0.1", 64, 3)));
    assert!(take(&u, "10.0.0.2", 64, 3).is_ok());
    assert_eq!(total(&u), 3);
}

#[test]
fn the_total_cap_binds_across_addresses_and_is_reported_as_total() {
    let u = Arc::new(Unauth::default());
    let a1 = take(&u, "10.0.0.1", 3, 8);
    let a2 = take(&u, "10.0.0.1", 3, 8);
    let b1 = take(&u, "10.0.0.2", 3, 8);
    assert!(a1.is_ok() && a2.is_ok() && b1.is_ok());
    // A third address is refused by the total, not by a share.
    assert!(is_total(&take(&u, "10.0.0.3", 3, 8)));
    // So is an address already holding places: the total is checked first.
    assert!(is_total(&take(&u, "10.0.0.1", 3, 8)));
    drop(b1);
    assert!(take(&u, "10.0.0.3", 3, 8).is_ok());
}

#[test]
fn dropping_a_slot_gives_back_both_counts_and_leaves_no_map_entry() {
    let u = Arc::new(Unauth::default());
    for _ in 0..50 {
        let held: Vec<Taken> = (0..2).map(|_| take(&u, "10.0.0.1", 64, 2)).collect();
        assert!(held.iter().all(Result::is_ok));
        assert!(is_address(&take(&u, "10.0.0.1", 64, 2)));
        assert_eq!(total(&u), 2);
        assert_eq!(tracked(&u), 1);
        drop(held);
        assert_eq!(total(&u), 0);
        assert_eq!(tracked(&u), 0);
    }
    // One freed place of two is one place again, not two.
    let first = take(&u, "10.0.0.1", 64, 2);
    let second = take(&u, "10.0.0.1", 64, 2);
    drop(first);
    assert_eq!(tracked(&u), 1);
    assert!(take(&u, "10.0.0.1", 64, 2).is_ok());
    drop(second);
}

#[test]
fn a_share_of_zero_reads_as_one() {
    let u = Arc::new(Unauth::default());
    let one = take(&u, "10.0.0.1", 64, 0);
    assert!(one.is_ok());
    assert!(is_address(&take(&u, "10.0.0.1", 64, 0)));
    assert!(take(&u, "10.0.0.2", 64, 0).is_ok());
}

#[test]
fn a_share_above_the_total_never_binds() {
    let u = Arc::new(Unauth::default());
    let held: Vec<Taken> = (0..4).map(|_| take(&u, "10.0.0.1", 4, 100)).collect();
    assert!(held.iter().all(Result::is_ok));
    // Only the total refuses, and says so.
    assert!(is_total(&take(&u, "10.0.0.1", 4, 100)));
}

#[test]
fn addresses_in_one_ipv6_64_share_a_share_and_another_64_does_not() {
    let u = Arc::new(Unauth::default());
    let a = take(&u, "2001:db8:1:2::1", 64, 1);
    assert!(a.is_ok());
    assert!(is_address(&take(&u, "2001:db8:1:2:ffff::5", 64, 1)));
    assert!(take(&u, "2001:db8:1:3::1", 64, 1).is_ok());
}

#[test]
fn an_ipv4_mapped_ipv6_address_shares_with_its_ipv4_address() {
    let u = Arc::new(Unauth::default());
    let a = take(&u, "10.0.0.1", 64, 1);
    assert!(a.is_ok());
    assert!(is_address(&take(&u, "::ffff:10.0.0.1", 64, 1)));
    assert!(take(&u, "::ffff:10.0.0.2", 64, 1).is_ok());
}

#[test]
fn many_threads_taking_and_dropping_never_exceed_either_limit_and_end_at_zero() {
    const MAX: usize = 5;
    const PER: usize = 2;
    const ADDRS: [&str; 4] = ["10.0.0.1", "10.0.0.2", "10.0.0.3", "2001:db8::1"];
    let u = Arc::new(Unauth::default());
    let live: Arc<[AtomicUsize; 4]> = Arc::new(Default::default());
    let live_total = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let (u, live, live_total) =
                (Arc::clone(&u), Arc::clone(&live), Arc::clone(&live_total));
            std::thread::spawn(move || {
                for i in 0..2000 {
                    let k = (t + i) % ADDRS.len();
                    if let Ok(slot) = take(&u, ADDRS[k], MAX, PER) {
                        let mine = live[k].fetch_add(1, Ordering::SeqCst) + 1;
                        let all = live_total.fetch_add(1, Ordering::SeqCst) + 1;
                        assert!(mine <= PER, "address {k} holds {mine}");
                        assert!(all <= MAX, "total holds {all}");
                        std::thread::yield_now();
                        // Counted down before the place is given back.
                        live[k].fetch_sub(1, Ordering::SeqCst);
                        live_total.fetch_sub(1, Ordering::SeqCst);
                        drop(slot);
                    }
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(total(&u), 0);
    assert_eq!(tracked(&u), 0);
}
