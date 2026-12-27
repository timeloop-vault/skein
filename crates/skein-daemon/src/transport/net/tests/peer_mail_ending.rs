//! Queued mail that ends because a link or credential goes (#1112), over two
//! whole daemons: the unlinked hooks reach the router, and notices are written.

use serde_json::{Value, json};
use skein_proto::peers::PeerLinkState;
use skein_proto::request::PeersRequest;
use skein_proto::{Request, events::Replay};

use super::peer_dial_support::{SideB, dispatcher_link, now};
use super::peer_mail_send::{send, sender};
use super::peer_mail_support::{Pair, Way, rooms};
use super::support_http::eventually;
use crate::agent_api::state::MAIL_CHANGED_EVENT;
use crate::agent_api::tests::{harness, room, save};
use crate::daemon::Daemon;
use crate::db::test_support::set_outbox_expiry;
use crate::db::{HarnessMessageRow, OutboxState};
use crate::peer_mail::{NewSend, SendOutcome};

/// How often the daemon said the mailbox of `room`/`harness` moved.
fn mail_changed(daemon: &Daemon, room: &str, harness: &str) -> usize {
    let events = &daemon.event_seq;
    let Replay::Events { events, .. } = events.subscribe(events.instance_id(), 0) else {
        panic!("the event log has a gap");
    };
    events
        .iter()
        .filter(|e| e.event == MAIL_CHANGED_EVENT)
        .filter(|e| {
            let v: Value = serde_json::from_str(&e.payload).unwrap();
            v["roomId"] == room && v["harnessId"] == harness
        })
        .count()
}

pub(super) fn notices(daemon: &Daemon, room: &str, harness: &str) -> Vec<HarnessMessageRow> {
    let mut mail = daemon.db.all_harness_messages(room, harness).unwrap();
    mail.retain(|m| m.notice.is_some());
    mail
}

/// Queues one message from `s1`/`h1` while there is no connection.
pub(super) async fn queue(pair: &Pair, way: Way, body: &str) -> String {
    match pair.send(way, body).await {
        SendOutcome::Queued { message_id } => message_id,
        other => panic!("{other:?}"),
    }
}

async fn paused_with_mail(way: Way) -> (Pair, Vec<String>) {
    let pair = Pair::linked(None).await;
    pair.pause().await;
    let ids = vec![
        queue(&pair, way, "one").await,
        queue(&pair, way, "two").await,
    ];
    (pair, ids)
}

/// Every message failed as `unlinked`, each with its one notice.
async fn ended_unlinked(pair: &Pair, way: Way, ids: &[String]) {
    let daemon = pair.sender(way);
    eventually("the notices and the hook", || {
        notices(daemon, "s1", "h1").len() >= ids.len() && mail_changed(daemon, "s1", "h1") > 0
    })
    .await;
    for id in ids {
        let row = pair.outbox(way, id);
        assert_eq!(row.state, OutboxState::Failed);
        assert_eq!(row.last_error.as_deref(), Some("unlinked"));
    }
    let told = notices(daemon, "s1", "h1");
    let about: Vec<_> = told
        .iter()
        .filter_map(|m| m.about_message_id.clone())
        .collect();
    assert_eq!(about, ids);
    let to = format!("{}/s1", pair.receiver(way).identity.daemon_id);
    assert_eq!(
        told[0].body,
        format!(
            "Your message {} to {to} was not delivered: the link to that machine was removed \
             (unlinked).",
            ids[0]
        )
    );
    assert_eq!(pair.inbox(way), []);
}

async fn peers(daemon: &Daemon, request: PeersRequest) {
    dispatcher_link(daemon)
        .request(Request::Peers(request), None)
        .await
        .unwrap();
}

/// A device paired with `daemon` for an hour.
fn device(daemon: &Daemon) -> String {
    let open = daemon
        .devices
        .open_pairing(None, Some(3600), now())
        .unwrap();
    daemon
        .devices
        .redeem(open.code.expose(), None, now())
        .unwrap()
        .device_id
}

#[tokio::test(flavor = "multi_thread")]
async fn unlinking_ends_the_queued_mail_with_notices() {
    let (pair, ids) = paused_with_mail(Way::AToB).await;
    let there = pair.b.id.clone();
    let unlink = PeersRequest::Unlink {
        daemon_id: there.clone(),
    };
    peers(&pair.a, unlink).await;
    ended_unlinked(&pair, Way::AToB, &ids).await;

    let (state, _) = sender(&pair.a);
    let err = send(&state, &format!("{there}/s1"), "more")
        .await
        .unwrap_err();
    assert!(
        err.message().starts_with("unknown_daemon: "),
        "{}",
        err.message()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_peer_ends_the_mail_queued_for_it() {
    let (pair, ids) = paused_with_mail(Way::BToA).await;
    let revoke = PeersRequest::Revoke {
        daemon_id: pair.a.identity.daemon_id.clone(),
        credential_id: None,
    };
    peers(&pair.b.daemon, revoke).await;
    ended_unlinked(&pair, Way::BToA, &ids).await;
}

/// Re-mints for `a` from a new device, which replaces without ending anything.
fn minted_by_a_device(pair: &Pair) -> String {
    let device = device(&pair.b.daemon);
    pair.b.mint(&pair.a.identity.daemon_id, Some(&device));
    device
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_the_minting_device_ends_the_mail_queued_for_the_peer() {
    let (pair, ids) = paused_with_mail(Way::BToA).await;
    let device = minted_by_a_device(&pair);
    pair.b.daemon.devices.revoke(&device, now()).unwrap();
    ended_unlinked(&pair, Way::BToA, &ids).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_expiry_sweep_ends_the_mail_queued_for_the_peer() {
    let (pair, ids) = paused_with_mail(Way::BToA).await;
    minted_by_a_device(&pair);
    let later = now() + 2 * 3600 * 1000;
    pair.b.daemon.devices.close_expired_peers(later).unwrap();
    ended_unlinked(&pair, Way::BToA, &ids).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_re_mint_for_the_same_daemon_ends_nothing() {
    let (pair, ids) = paused_with_mail(Way::BToA).await;
    let token = pair.b.mint(&pair.a.identity.daemon_id, None);
    pair.a
        .peer_links
        .link(pair.b.link_at(pair.b.addr.port(), &token), now())
        .unwrap();
    for id in &ids {
        pair.delivered(Way::BToA, id).await;
    }
    assert_eq!(pair.inbox(Way::BToA).len(), 2);
    assert_eq!(notices(&pair.b.daemon, "s1", "h1"), []);
}

/// `from` dials `to`.
fn dial(from: &SideB, to: &SideB) {
    let token = to.mint(&from.id, None);
    from.daemon
        .peer_links
        .link(to.link_at(to.addr.port(), &token), now())
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn unlinking_one_of_two_links_keeps_and_delivers_the_mail() {
    let (x, y) = (SideB::start().await, SideB::start().await);
    for side in [&x, &y] {
        rooms(&side.daemon);
        side.daemon.peer_links.start(dispatcher_link(&side.daemon));
    }
    dial(&x, &y);
    dial(&y, &x);
    eventually("both links", || {
        x.daemon.peer_links.is_live(&y.id) && y.daemon.peer_links.is_live(&x.id)
    })
    .await;
    x.daemon
        .peer_links
        .set_enabled(&y.id, false, now())
        .unwrap();
    y.daemon
        .peer_links
        .set_enabled(&x.id, false, now())
        .unwrap();
    eventually("no connection", || {
        x.peer_of(&y.id).is_none() && y.peer_of(&x.id).is_none()
    })
    .await;

    let message = NewSend {
        to_daemon_id: y.id.clone(),
        to_id: "s1".to_owned(),
        from_room_id: "s1".to_owned(),
        from_harness_id: Some("h1".to_owned()),
        body: "still going".to_owned(),
        ..Default::default()
    };
    let sent = x.daemon.mail_router.send(message).await.unwrap();
    let SendOutcome::Queued { message_id } = sent else {
        panic!("{sent:?}");
    };
    x.daemon.peer_links.unlink(&y.id).unwrap();
    y.daemon.peer_links.set_enabled(&x.id, true, now()).unwrap();

    let row = || x.daemon.db.outbox_message(&message_id).unwrap().unwrap();
    eventually("the delivery", || row().state == OutboxState::Delivered).await;
    let got = y.daemon.db.all_harness_messages("s1", "h1").unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(notices(&x.daemon, "s1", "h1"), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dialer_whose_credential_was_revoked_keeps_its_queue() {
    let (mut pair, ids) = paused_with_mail(Way::AToB).await;
    let a_id = pair.a.identity.daemon_id.clone();
    pair.b
        .daemon
        .devices
        .revoke_peer(&a_id, None, now())
        .unwrap();
    pair.a
        .peer_links
        .set_enabled(&pair.b.id, true, now())
        .unwrap();
    eventually("the refusal", || {
        pair.a.peer_links.entries()[0].state == PeerLinkState::Refused
    })
    .await;

    // The second message's expiry shows the restarted router has looked.
    set_outbox_expiry(&pair.a.db, &ids[1], 1);
    pair.restart_sender(Way::AToB).await;
    eventually("the sweep", || {
        pair.outbox(Way::AToB, &ids[1]).state == OutboxState::Expired
    })
    .await;
    assert_eq!(pair.outbox(Way::AToB, &ids[0]).state, OutboxState::Queued);
    let told = notices(&pair.a, "s1", "h1");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].about_message_id.as_deref(), Some(ids[1].as_str()));
}

/// The sending harness is gone and the first one left runs an agent that
/// cannot see the mail tools: the lead is the next, not the first by kind.
#[tokio::test(flavor = "multi_thread")]
async fn a_notice_for_a_closed_harness_goes_to_the_lead_that_can_read_it() {
    let (pair, ids) = paused_with_mail(Way::AToB).await;
    let cwd = tempfile::tempdir().unwrap();
    let agents = cwd.path().join(".claude").join("agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("narrow.md"),
        "---\nname: narrow\ntools: Read\n---\n",
    )
    .unwrap();
    let mut blind = harness("h0", "claude", "narrow");
    blind.agent = Some("narrow".to_owned());
    let mut s1 = room("s1", vec![blind, harness("h9", "claude", "other")]);
    s1.cwd = Some(json!(cwd.path()).as_str().unwrap().to_owned());
    save(&pair.a.db, &[s1]);

    pair.a.peer_links.unlink(&pair.b.id).unwrap();
    eventually("the notices", || {
        notices(&pair.a, "s1", "h9").len() == ids.len()
    })
    .await;
    assert_eq!(notices(&pair.a, "s1", "h0"), []);
}
