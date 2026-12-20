//! Commands that overlap in time (#987): they are serialized, so what one
//! decided is never undone by another's older copy of the list.

use std::time::Duration;

use tokio::sync::Notify;

use super::*;

/// Lets the other tasks run for a moment.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(30)).await;
}

fn spawn_pair(
    rig: &Rig,
) -> tokio::task::JoinHandle<Result<HostView, super::super::pair_error::HostError>> {
    let svc = Arc::clone(&rig.svc);
    tokio::spawn(async move { svc.pair("example.test", 7000, &pairing(), "").await })
}

fn ids(rig: &Rig) -> Vec<String> {
    rig.svc
        .list()
        .unwrap()
        .into_iter()
        .map(|v| v.daemon_id)
        .collect()
}

#[tokio::test]
async fn a_remove_that_runs_during_a_pair_is_not_undone_by_it() {
    let rig = Rig::new();
    rig.pair("b", "tok-b").await;
    let release = Arc::new(Notify::new());
    *rig.pairer.block.lock() = Some(Arc::clone(&release));
    rig.pairer.push(Ok(answer("a", "tok-a")));

    let pairing = spawn_pair(&rig);
    rig.pairer.entered.notified().await;
    let svc = Arc::clone(&rig.svc);
    let removal = tokio::spawn(async move { svc.remove("b").await });
    settle().await;
    assert!(!removal.is_finished(), "the remove waits for the pair");
    release.notify_one();

    pairing.await.unwrap().unwrap();
    removal.await.unwrap().unwrap();
    assert_eq!(ids(&rig), ["a"]);
    assert_eq!(rig.tokens.get("b").unwrap(), None);
    assert_eq!(rig.tokens.get("a").unwrap().as_deref(), Some("tok-a"));
    assert!(!rig.file().contains("\"b\""));
    assert!(rig.conns.state("b").is_none());
}

#[tokio::test]
async fn two_pairs_at_once_are_both_listed_with_their_tokens_and_connections() {
    let rig = Rig::new();
    let release = Arc::new(Notify::new());
    *rig.pairer.block.lock() = Some(Arc::clone(&release));
    rig.pairer.push(Ok(answer("a", "tok-a")));
    rig.pairer.push(Ok(answer("b", "tok-b")));

    let first = spawn_pair(&rig);
    rig.pairer.entered.notified().await;
    let second = spawn_pair(&rig);
    settle().await;
    assert_eq!(rig.pairer.calls(), 1, "the second pair waits its turn");
    *rig.pairer.block.lock() = None;
    release.notify_one();

    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    let mut listed = ids(&rig);
    listed.sort();
    assert_eq!(listed, ["a", "b"]);
    assert!(rig.file().contains("\"a\"") && rig.file().contains("\"b\""));
    assert_eq!(rig.conns.connects.lock().len(), 2);
    assert!(rig.tokens.get("a").unwrap().is_some() && rig.tokens.get("b").unwrap().is_some());
}

#[tokio::test]
async fn a_disable_that_lands_during_a_pair_leaves_no_supervisor() {
    let rig = Rig::new();
    let release = Arc::new(Notify::new());
    *rig.pairer.block.lock() = Some(Arc::clone(&release));
    rig.pairer.push(Ok(answer("a", "tok-a")));

    let pairing = spawn_pair(&rig);
    rig.pairer.entered.notified().await;
    let svc = Arc::clone(&rig.svc);
    let disable = tokio::spawn(async move { svc.set_enabled("a", false).await });
    settle().await;
    release.notify_one();

    pairing.await.unwrap().unwrap();
    // The pair finished first, then the disable ran on the list it left.
    let view = disable.await.unwrap().unwrap();
    assert!(!view.enabled);
    assert!(
        rig.conns.state("a").is_none(),
        "no live supervisor for a disabled host"
    );
    assert!(!rig.svc.list().unwrap()[0].enabled);
}

#[tokio::test]
async fn an_enabled_host_reads_connecting_until_startup_reaches_it() {
    let dir = tempfile::tempdir().unwrap();
    let first = Rig::in_dir(dir, None);
    seeded(&first, &[("on", true), ("bare", true), ("off", false)]);
    let rig = Rig::in_dir(first.dir, None);
    rig.tokens.set("on", "tok-on").unwrap();

    let before = rig.svc.list().unwrap();
    assert_eq!(before[0].state, Some(DaemonState::Connecting));
    assert_eq!(before[1].state, Some(DaemonState::Connecting));
    assert!(before[2].state.is_none());

    rig.svc.start_enabled().await;

    let after = rig.svc.list().unwrap();
    assert_eq!(after[0].state, Some(connected()));
    assert!(is_no_token(&after[1]));
}

#[tokio::test]
async fn the_local_refusal_says_the_device_exists_and_how_to_remove_it() {
    let rig = Rig::new();
    *rig.conns.local.lock() = Some("d1".into());
    rig.pairer.push(Ok(answer("d1", SECRET)));

    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();

    assert_eq!(e.code, Code::IsLocal);
    assert!(
        e.message.contains("skeind devices revoke dev-d1"),
        "{}",
        e.message
    );
    assert!(!e.message.contains(SECRET));
}

#[tokio::test]
async fn a_keychain_write_failure_after_the_code_was_spent_says_so() {
    let rig = Rig::new();
    rig.tokens.set_failing_writes(true);
    rig.pairer.push(Ok(answer("d1", SECRET)));

    let e = rig
        .svc
        .pair("example.test", 7000, &pairing(), "")
        .await
        .unwrap_err();

    assert_eq!(e.code, Code::KeychainFailed);
    assert!(
        e.message.contains("skeind devices revoke dev-d1"),
        "{}",
        e.message
    );
    assert!(
        e.message.contains("was created on the host"),
        "{}",
        e.message
    );
    assert!(!e.message.contains(SECRET));
    assert!(rig.conns.connects.lock().is_empty());
    assert!(rig.file().is_empty());
}
