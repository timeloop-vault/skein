//! Frames mode over the socket (#796): a re-attach starts with a redraw of
//! what happened while no view was attached, and a counter that runs across
//! the attach leaves no hole between the snapshot and the live frames. The
//! stream is fed to a stand-in terminal (the same engine a viewer's grid
//! follows), so what is checked is the screen, not the byte layout.

use serde_json::json;

use super::support_e2e::{Attached, E2e, detach, echo_pair, ordered, pty_write, until};
use crate::pty::TerminalMode;
use crate::pty::engine::TerminalEngine;

fn frames() -> E2e {
    let e = E2e::start(TerminalMode::Frames, true);
    assert_eq!(e.d.pty.terminal_mode(), TerminalMode::Frames);
    e
}

/// The numbers of the counter rows on `screen`, top to bottom.
fn counter_rows(screen: &[String]) -> Vec<u32> {
    screen
        .iter()
        .filter_map(|r| r.trim().strip_prefix("sk796c")?.parse().ok())
        .collect()
}

fn consecutive(numbers: &[u32]) -> bool {
    numbers.windows(2).all(|w| w[1] == w[0] + 1)
}

#[cfg(windows)]
const LAST: u32 = 3000;
#[cfg(not(windows))]
const LAST: u32 = 300;

/// A command that prints `sk796c1` .. `sk796c<LAST>`, one per line. The
/// typed text has no digit right after `sk796c`, so it is never counted.
fn counter_command() -> String {
    if cfg!(windows) {
        format!("for /L %i in (1,1,{LAST}) do @echo sk796c%i\r\n")
    } else {
        format!("i=0; while [ $i -lt {LAST} ]; do i=$((i+1)); echo sk796c$i; sleep 0.02; done\r\n")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_connection_attaching_first_sees_what_was_printed_while_detached_then_live_output() {
    let e = frames();
    let a_client = e.client().await;
    let mut a = Attached::open(&a_client, 24, 80).await;
    let (typed, before) = echo_pair("before");
    a.type_in(&a_client, &typed).await;
    a.wait_screen(&before).await;
    assert_eq!(a.grids.first(), Some(&(24, 80)), "the grid comes first");

    assert_eq!(
        ordered(&a_client, detach(Some(a.attach_id))).await,
        json!(true)
    );
    a.ended().await;

    // Output while nobody watches: typed with no attach id (no owner).
    let (typed2, during) = echo_pair("during");
    let sent = ordered(&a_client, pty_write(&a.pty_id, None, &typed2)).await;
    assert_eq!(sent, serde_json::Value::Null);
    until("the daemon's own screen shows it", || {
        e.d.pty
            .screen_text(&a.pty_id)
            .is_some_and(|rows| rows.iter().any(|r| r.contains(&during)))
    })
    .await;

    // A viewer on a NEW connection: the first frame redraws the screen.
    let b_client = e.client().await;
    let mut b = Attached::open(&b_client, 24, 80).await;
    assert_eq!(b.reply["started"], json!(false));
    b.read_until("the first frame", |b| b.data_items >= 1).await;
    assert_eq!(b.grids.first(), Some(&(24, 80)));
    assert!(b.screen_has(&during), "{:?}", b.screen.screen_text());
    assert!(b.screen_has(&before), "{:?}", b.screen.screen_text());

    // Live frames follow on the same stream.
    let (typed3, live) = echo_pair("live");
    b.type_in(&b_client, &typed3).await;
    b.wait_screen(&live).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_counter_running_across_the_attach_has_no_missing_number_between_snapshot_and_live() {
    let e = frames();
    let client = e.client().await;
    let first = Attached::open(&client, 24, 80).await;
    let pty_id = first.pty_id.clone();
    assert_eq!(
        ordered(&client, detach(Some(first.attach_id))).await,
        json!(true)
    );

    // The counter starts with no view attached ...
    let sent = ordered(&client, pty_write(&pty_id, None, &counter_command())).await;
    assert_eq!(sent, serde_json::Value::Null);
    let seen = |at_least: u32| {
        let pty = e.d.pty.clone();
        let id = pty_id.clone();
        move || {
            pty.screen_text(&id)
                .and_then(|rows| counter_rows(&rows).last().copied())
                .is_some_and(|n| n >= at_least)
        }
    };
    until("the counter is under way", seen(20)).await;

    // ... and a view attaches while it prints.
    let late_client = e.client().await;
    let mut late = Attached::open(&late_client, 24, 80).await;
    let mut frames_checked = 0usize;
    late.read_until("the counter's last number", |v| {
        let screen = v.screen.screen_text();
        let rows = counter_rows(&screen);
        assert!(
            consecutive(&rows),
            "a hole in the counter on screen after {} items: {rows:?}",
            v.data_items
        );
        frames_checked += 1;
        rows.last() == Some(&LAST)
    })
    .await;
    assert!(frames_checked > 1);
    assert!(late.data_items >= 1);

    // Once everything settled, the viewer's screen is the daemon's screen.
    let daemon_screen = || e.d.pty.screen_text(&pty_id).unwrap();
    late.read_until("the same screen as the daemon's", |v| {
        v.screen.screen_text() == daemon_screen()
    })
    .await;
}
