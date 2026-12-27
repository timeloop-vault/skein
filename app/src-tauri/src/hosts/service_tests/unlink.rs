//! Taking a link back (#1110): the switch off, a revoke that has to wait,
//! re-pair, remove, pause and resume, and commands that overlap.

use std::time::Duration;

use tokio::sync::Notify;

use super::link::{
    LOCAL, assert_no_token, linked, paired, revoke_of, saved_ids, unlink as unlink_call,
};
use super::*;

fn disconnect(rig: &Rig) {
    rig.conns
        .states
        .lock()
        .insert("d1".into(), DaemonState::Connecting);
}

fn pending(credential: &str) -> (Option<String>, Option<String>) {
    (None, Some(credential.to_owned()))
}

#[tokio::test]
async fn off_unlinks_before_it_revokes_and_clears_both_ids() {
    let rig = linked().await;
    let changes = rig.changes();
    let view = rig.svc.set_linked("d1", false).await.unwrap();
    assert_eq!(
        rig.conns.take_log(),
        [unlink_call(), revoke_of("cred-d1-1")]
    );
    assert_eq!(saved_ids(&rig), (None, None));
    assert!(!view.revoke_pending);
    assert!(rig.changes() > changes);
    assert_no_token(&rig, None);
}

#[tokio::test]
async fn off_with_the_host_unreachable_revokes_after_a_restart() {
    let rig = linked().await;
    disconnect(&rig);
    let view = rig.svc.set_linked("d1", false).await.unwrap();
    assert_eq!(rig.conns.take_log(), [unlink_call()]);
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));
    assert!(view.revoke_pending);
    assert_no_token(&rig, None);

    let rig = Rig::in_dir(rig.dir, None);
    *rig.conns.local.lock() = Some(LOCAL.into());
    let view = rig.svc.list().unwrap().remove(0);
    assert_eq!(serde_json::to_value(&view).unwrap()["revokePending"], true);
    // Nothing is sent before the host is there.
    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), []);

    rig.conns.states.lock().insert("d1".into(), connected());
    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), [revoke_of("cred-d1-1")]);
    assert_eq!(saved_ids(&rig), (None, None));
    assert!(!rig.svc.list().unwrap()[0].revoke_pending);
    assert_eq!(rig.changes(), 1);
    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), []);
}

#[tokio::test]
async fn a_revoke_waits_for_the_local_id() {
    let rig = linked().await;
    disconnect(&rig);
    rig.svc.set_linked("d1", false).await.unwrap();
    rig.conns.take_log();
    rig.conns.states.lock().insert("d1".into(), connected());
    *rig.conns.local.lock() = None;

    rig.svc.on_host_connected("d1").await;
    rig.svc.on_local_connected().await;
    assert_eq!(rig.conns.take_log(), []);
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));

    *rig.conns.local.lock() = Some(LOCAL.into());
    rig.svc.on_local_connected().await;
    assert_eq!(
        rig.conns.take_log(),
        [Call::SetEnabled("d1".into(), true), revoke_of("cred-d1-1")]
    );
    assert_eq!(saved_ids(&rig), (None, None));
}

#[tokio::test]
async fn unknown_daemon_counts_as_done_for_unlink_and_revoke() {
    let rig = linked().await;
    rig.conns.fail("unlink", "unknown_daemon");
    rig.conns.fail("revoke", "unknown_daemon");
    rig.svc.set_linked("d1", false).await.unwrap();
    assert_eq!(
        rig.conns.take_log(),
        [unlink_call(), revoke_of("cred-d1-1")]
    );
    assert_eq!(saved_ids(&rig), (None, None));
}

#[tokio::test]
async fn another_unlink_failure_changes_nothing() {
    let rig = linked().await;
    rig.conns.fail("unlink", "timeout");
    let (file, changes) = (rig.file(), rig.changes());
    let e = rig.svc.set_linked("d1", false).await.unwrap_err();
    assert_eq!(e.code, Code::LinkFailed);
    assert_eq!(rig.conns.take_log(), [unlink_call()]);
    assert_eq!((rig.file(), rig.changes()), (file, changes));
    assert_no_token(&rig, Some(&e));
}

#[tokio::test]
async fn a_failed_revoke_stays_pending() {
    let rig = linked().await;
    rig.conns.fail("revoke", "timeout");
    let view = rig.svc.set_linked("d1", false).await.unwrap();
    assert!(view.revoke_pending);
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));
    assert_no_token(&rig, None);
}

#[tokio::test]
async fn off_works_on_a_disabled_host() {
    let rig = linked().await;
    rig.svc.set_enabled("d1", false).await.unwrap();
    rig.conns.take_log();
    let view = rig.svc.set_linked("d1", false).await.unwrap();
    assert_eq!(rig.conns.take_log(), [unlink_call()]);
    assert!(view.revoke_pending && !view.enabled);
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));
}

#[tokio::test]
async fn linking_again_clears_a_pending_revoke() {
    let rig = linked().await;
    disconnect(&rig);
    rig.svc.set_linked("d1", false).await.unwrap();
    rig.conns.states.lock().insert("d1".into(), connected());

    rig.svc.set_linked("d1", true).await.unwrap();
    assert_eq!(saved_ids(&rig), (Some("cred-d1-2".into()), None));
    rig.conns.take_log();
    // A late flush has nothing to send.
    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), []);
}

async fn assert_repair(unlink_error: Option<&str>) {
    let rig = linked().await;
    if let Some(error) = unlink_error {
        rig.conns.fail("unlink", error);
    }
    let mut again = answer("d1", "tok-two");
    again.device_id = "dev-new".into();
    rig.pairer.push(Ok(again));

    rig.svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap();

    assert_eq!(
        rig.conns.take_log(),
        [
            unlink_call(),
            Call::Connect("d1".into()),
            revoke_of("cred-d1-1")
        ]
    );
    let seen = rig.conns.seen.lock().clone();
    assert!(
        seen[0].1.contains("dev-d1") && !seen[0].1.contains("dev-new"),
        "unlinked before the new entry was saved: {}",
        seen[0].1
    );
    assert!(seen[1].1.contains("\"pendingRevoke\": \"cred-d1-1\""));
    assert!(!seen[1].1.contains("peerCredentialId"));
    assert_eq!(saved_ids(&rig), (None, None));
    assert_no_token(&rig, None);
}

#[tokio::test]
async fn a_re_pair_unlinks_and_revokes_over_the_new_connection() {
    assert_repair(None).await;
}

#[tokio::test]
async fn a_re_pair_goes_on_when_the_unlink_fails() {
    assert_repair(Some("timeout")).await;
}

#[tokio::test]
async fn a_re_pair_that_fails_after_a_failed_unlink_keeps_the_id() {
    let rig = linked().await;
    rig.conns.fail("unlink", "timeout");
    rig.tokens.set_failing_writes(true);
    rig.pairer.push(Ok(answer("d1", "tok-two")));
    let file = rig.file();
    rig.svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();
    assert_eq!(rig.file(), file);
}

#[tokio::test]
async fn a_re_pair_keeps_a_revoke_it_cannot_send() {
    let rig = linked().await;
    rig.conns.fail("revoke", "timeout");
    rig.pair("d1", "tok-two").await;
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));
}

#[tokio::test]
async fn a_re_pair_that_fails_after_the_unlink_still_owes_the_revoke() {
    let rig = linked().await;
    rig.tokens.set_failing_writes(true);
    rig.pairer.push(Ok(answer("d1", "tok-two")));
    let changes = rig.changes();

    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();

    assert_eq!(e.code, Code::KeychainFailed);
    assert_eq!(rig.conns.take_log(), [unlink_call()]);
    assert_eq!(saved_ids(&rig), pending("cred-d1-1"));
    assert!(rig.svc.list().unwrap()[0].revoke_pending);
    assert!(rig.changes() > changes);
    assert_no_token(&rig, Some(&e));

    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), [revoke_of("cred-d1-1")]);
    assert_eq!(saved_ids(&rig), (None, None));
}

#[tokio::test]
async fn remove_unlinks_revokes_and_then_drops_the_connection() {
    let rig = linked().await;
    rig.svc.remove("d1").await.unwrap();
    assert_eq!(
        rig.conns.take_log(),
        [
            unlink_call(),
            revoke_of("cred-d1-1"),
            Call::Remove("d1".into())
        ]
    );
    assert!(rig.svc.list().unwrap().is_empty());
    assert_no_token(&rig, None);
}

async fn assert_remove_refused(rig: Rig) {
    rig.conns.fail("unlink", "timeout");
    let file = rig.file();
    let e = rig.svc.remove("d1").await.unwrap_err();
    assert_eq!(e.code, Code::LinkFailed);
    assert!(e.message.contains("try again"), "{}", e.message);
    assert_eq!(rig.conns.take_log(), [unlink_call()]);
    assert_eq!(rig.file(), file);
    assert_eq!(rig.tokens.get("d1").unwrap().as_deref(), Some(SECRET));
    assert_no_token(&rig, Some(&e));
}

#[tokio::test]
async fn remove_keeps_a_linked_host_whose_link_stays() {
    assert_remove_refused(linked().await).await;
}

#[tokio::test]
async fn remove_keeps_a_host_without_a_credential_when_the_unlink_fails() {
    assert_remove_refused(paired().await).await;
}

#[tokio::test]
async fn remove_sends_a_revoke_still_owed() {
    let rig = linked().await;
    disconnect(&rig);
    rig.svc.set_linked("d1", false).await.unwrap();
    rig.conns.states.lock().insert("d1".into(), connected());
    rig.conns.take_log();
    rig.svc.remove("d1").await.unwrap();
    assert_eq!(
        rig.conns.take_log(),
        [
            unlink_call(),
            revoke_of("cred-d1-1"),
            Call::Remove("d1".into())
        ]
    );
}

#[tokio::test]
async fn an_unreachable_host_or_a_failed_revoke_does_not_stop_a_remove() {
    for unreachable in [true, false] {
        let rig = linked().await;
        if unreachable {
            disconnect(&rig);
        } else {
            rig.conns.fail("revoke", "timeout");
        }
        rig.svc.remove("d1").await.unwrap();
        assert!(rig.svc.list().unwrap().is_empty());
        let log = rig.conns.take_log();
        assert_eq!(log.contains(&revoke_of("cred-d1-1")), !unreachable);
        assert_eq!(log.last(), Some(&Call::Remove("d1".into())));
    }
}

#[tokio::test]
async fn disable_and_enable_are_told_to_the_local_daemon() {
    for error in [None, Some("timeout")] {
        let rig = linked().await;
        if let Some(error) = error {
            rig.conns.fail("set_enabled", error);
        }
        let view = rig.svc.set_enabled("d1", false).await.unwrap();
        assert!(!view.enabled);
        assert_eq!(
            rig.conns.take_log(),
            [
                Call::SetEnabled("d1".into(), false),
                Call::Remove("d1".into())
            ]
        );
        let view = rig.svc.set_enabled("d1", true).await.unwrap();
        assert!(view.enabled);
        assert_eq!(
            rig.conns.take_log(),
            [
                Call::SetEnabled("d1".into(), true),
                Call::Connect("d1".into())
            ]
        );
        // The link itself is kept.
        assert_eq!(saved_ids(&rig), (Some("cred-d1-1".into()), None));
    }
}

#[tokio::test]
async fn a_local_connect_resends_every_hosts_value_past_an_error() {
    let rig = paired().await;
    rig.pair("d2", "tok-two").await;
    rig.pair("d3", "tok-three").await;
    rig.svc.set_enabled("d2", false).await.unwrap();
    rig.conns.take_log();
    rig.conns.fail("set_enabled d1", "timeout");

    rig.svc.on_local_connected().await;

    assert_eq!(
        rig.conns.take_log(),
        [
            Call::SetEnabled("d1".into(), true),
            Call::SetEnabled("d2".into(), false),
            Call::SetEnabled("d3".into(), true)
        ]
    );

    *rig.conns.local.lock() = None;
    rig.svc.on_local_connected().await;
    assert_eq!(rig.conns.take_log(), []);
}

/// Lets the other tasks run for a moment.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

#[tokio::test]
async fn a_remove_waits_for_a_link_that_is_under_way() {
    let rig = paired().await;
    let release = Arc::new(Notify::new());
    *rig.conns.block.lock() = Some(("link", Arc::clone(&release)));

    let svc = Arc::clone(&rig.svc);
    let linking = tokio::spawn(async move { svc.set_linked("d1", true).await });
    rig.conns.entered.notified().await;
    let svc = Arc::clone(&rig.svc);
    let removal = tokio::spawn(async move { svc.remove("d1").await });
    settle().await;
    assert!(!removal.is_finished(), "the remove waits for the link");
    release.notify_one();

    linking.await.unwrap().unwrap();
    removal.await.unwrap().unwrap();
    let log = rig.conns.take_log();
    assert!(
        matches!(log.as_slice(), [Call::Mint { .. }, Call::Link(_), ..]),
        "{log:?}"
    );
    assert_eq!(
        log[2..],
        [
            unlink_call(),
            revoke_of("cred-d1-1"),
            Call::Remove("d1".into())
        ]
    );
    assert!(rig.svc.list().unwrap().is_empty());
}

#[tokio::test]
async fn a_link_that_waited_for_a_remove_mints_nothing() {
    let rig = paired().await;
    let release = Arc::new(Notify::new());
    *rig.conns.block.lock() = Some(("unlink", Arc::clone(&release)));

    let svc = Arc::clone(&rig.svc);
    let removal = tokio::spawn(async move { svc.remove("d1").await });
    rig.conns.entered.notified().await;
    let svc = Arc::clone(&rig.svc);
    let linking = tokio::spawn(async move { svc.set_linked("d1", true).await });
    settle().await;
    assert!(!linking.is_finished(), "the link waits for the remove");
    release.notify_one();

    removal.await.unwrap().unwrap();
    let e = linking.await.unwrap().unwrap_err();
    assert_eq!(e.code, Code::UnknownHost);
    assert_eq!(
        rig.conns.take_log(),
        [unlink_call(), Call::Remove("d1".into())]
    );
}
