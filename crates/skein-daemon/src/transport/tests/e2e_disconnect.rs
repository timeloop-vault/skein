//! A connection that ends takes its terminal views with it (#800): the
//! daemon detaches each view the connection attached, so no stale viewer is
//! left in the frame hub (it could be the size owner), and the PTY itself
//! keeps running.

use serde_json::json;

use super::support_e2e::{Attached, E2e, HARNESS, echo_pair, until};

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_connection_detaches_its_views_and_the_next_client_owns_the_size() {
    let e = E2e::start(true);
    let a_client = e.client().await;
    let mut a = Attached::open(&a_client, 24, 80).await;
    let (typed, printed) = echo_pair("gone");
    a.type_in(&a_client, &typed).await;
    a.wait_screen(&printed).await;
    let pty_id = a.pty_id.clone();
    assert_eq!(e.d.pty.attach_id(&pty_id), Some(a.attach_id));

    // The app quits: its connection closes with no detach request.
    drop(a);
    drop(a_client);
    until("the view is detached", || {
        e.d.pty.attach_id(&pty_id).is_none()
    })
    .await;
    assert!(
        e.d.pty.is_alive(&pty_id),
        "a detach never stops the process"
    );
    assert_eq!(
        e.d.harness_runner.pty_id(HARNESS).as_deref(),
        Some(&*pty_id)
    );
    assert!(
        !e.d.harness_runner.detach_view(HARNESS),
        "nothing is left attached"
    );

    // A stale owner would keep the old 24x80; with none, the new view's
    // size is applied and it is the owner.
    let b_client = e.client().await;
    let mut b = Attached::open(&b_client, 31, 97).await;
    assert_eq!(b.reply["started"], json!(false));
    assert_eq!(b.pty_id, pty_id);
    assert_ne!(b.attach_id, 0);
    let (typed2, printed2) = echo_pair("next");
    b.type_in(&b_client, &typed2).await;
    b.wait_screen(&printed2).await;
    assert_eq!(
        b.grids.first(),
        Some(&(31, 97)),
        "the new view owns the size"
    );
}
