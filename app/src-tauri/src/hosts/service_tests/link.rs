//! The link switch turned on (#1110): what is sent, what is saved first, what
//! each failure leaves behind, and where the peer token may not show up.

use super::super::pair_error::HostError;
use super::*;

pub(super) const LOCAL: &str = "local-1";

/// Paired with `d1`, the local daemon answered, and the log empty.
pub(super) async fn paired() -> Rig {
    let rig = Rig::new();
    *rig.conns.local.lock() = Some(LOCAL.into());
    *rig.conns.file.lock() = Some(store::file_path(rig.dir.path()));
    rig.pair("d1", SECRET).await;
    rig.conns.take_log();
    rig.conns.seen.lock().clear();
    rig
}

pub(super) async fn linked() -> Rig {
    let rig = paired().await;
    rig.svc.set_linked("d1", true).await.unwrap();
    rig.conns.take_log();
    rig.conns.seen.lock().clear();
    rig
}

/// (`peerCredentialId`, `pendingRevoke`) of `d1` as saved.
pub(super) fn saved_ids(rig: &Rig) -> (Option<String>, Option<String>) {
    let list = store::load(rig.dir.path()).unwrap();
    let entry = list.get("d1").unwrap();
    (
        entry.peer_credential_id.clone(),
        entry.pending_revoke.clone(),
    )
}

pub(super) fn revoke_of(credential: &str) -> Call {
    Call::Revoke {
        host: "d1".into(),
        own: LOCAL.into(),
        credential: credential.into(),
    }
}

fn mint_named(name: &str) -> Call {
    Call::Mint {
        host: "d1".into(),
        own: LOCAL.into(),
        name: name.into(),
    }
}

pub(super) fn unlink() -> Call {
    Call::Unlink("d1".into())
}

/// The peer token is in neither the file, the views nor the error.
pub(super) fn assert_no_token(rig: &Rig, error: Option<&HostError>) {
    assert!(!rig.file().contains(PEER_TOKEN));
    let views = rig.svc.list().unwrap();
    assert!(!format!("{views:?}").contains(PEER_TOKEN));
    assert!(!serde_json::to_string(&views).unwrap().contains(PEER_TOKEN));
    if let Some(error) = error {
        assert!(!format!("{error:?}").contains(PEER_TOKEN));
        assert!(!serde_json::to_string(error).unwrap().contains(PEER_TOKEN));
    }
}

#[tokio::test]
async fn on_mints_saves_the_id_and_then_links() {
    let rig = paired().await;
    *rig.conns.own_name.lock() = Some("  My Mac  ".into());
    let changes = rig.changes();

    let view = rig.svc.set_linked("d1", true).await.unwrap();

    let log = rig.conns.take_log();
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0], mint_named("My Mac"));
    let Call::Link(link) = &log[1] else {
        panic!("{log:?}")
    };
    assert_eq!(link.daemon_id, "d1");
    assert_eq!(link.address, "example.test");
    assert_eq!(link.port, 7000);
    assert_eq!(link.key_hash, key());
    assert_eq!(link.label, "host d1");
    assert_eq!(link.token, PEER_TOKEN);
    let seen = rig.conns.seen.lock().clone();
    let (_, at_link) = seen.iter().find(|(m, _)| *m == "link").unwrap();
    assert!(
        at_link.contains("\"peerCredentialId\": \"cred-d1-1\""),
        "{at_link}"
    );
    assert_eq!(saved_ids(&rig), (Some("cred-d1-1".into()), None));
    assert!(!view.revoke_pending);
    assert!(rig.changes() > changes);
    assert_no_token(&rig, None);
    assert!(!format!("{view:?}").contains(PEER_TOKEN));
}

#[tokio::test]
async fn a_missing_or_blank_own_name_falls_back() {
    for name in [None, Some("   ".to_owned())] {
        let rig = paired().await;
        *rig.conns.own_name.lock() = name;
        rig.svc.set_linked("d1", true).await.unwrap();
        assert_eq!(rig.conns.take_log()[0], mint_named("Skein desktop"));
    }
}

#[tokio::test]
async fn on_again_links_anew_and_stores_the_new_id() {
    let rig = linked().await;
    rig.svc.set_linked("d1", true).await.unwrap();
    let log = rig.conns.take_log();
    assert!(
        matches!(log.as_slice(), [Call::Mint { .. }, Call::Link(_)]),
        "{log:?}"
    );
    assert_eq!(saved_ids(&rig), (Some("cred-d1-2".into()), None));
}

async fn assert_refused(rig: &Rig, code: Code) {
    let (file, changes) = (rig.file(), rig.changes());
    let e = rig.svc.set_linked("d1", true).await.unwrap_err();
    assert_eq!(e.code, code);
    assert_eq!(rig.conns.take_log(), []);
    assert_eq!((rig.file(), rig.changes()), (file, changes));
    assert_no_token(rig, Some(&e));
}

#[tokio::test]
async fn on_is_refused_without_a_connection_to_the_host() {
    let rig = paired().await;
    for state in [Some(DaemonState::Connecting), None] {
        match state {
            Some(s) => rig.conns.states.lock().insert("d1".into(), s),
            None => rig.conns.states.lock().remove("d1"),
        };
        assert_refused(&rig, Code::NotConnected).await;
    }
}

#[tokio::test]
async fn on_is_refused_for_a_disabled_host() {
    let rig = paired().await;
    rig.svc.set_enabled("d1", false).await.unwrap();
    // Even with a supervisor left over, the list decides.
    rig.conns.states.lock().insert("d1".into(), connected());
    rig.conns.take_log();
    assert_refused(&rig, Code::NotConnected).await;
}

#[tokio::test]
async fn on_is_refused_while_the_local_id_is_unknown() {
    let rig = paired().await;
    *rig.conns.local.lock() = None;
    assert_refused(&rig, Code::LocalUnavailable).await;
}

#[tokio::test]
async fn on_for_an_unknown_host_calls_nothing() {
    let rig = paired().await;
    for on in [true, false] {
        let e = rig.svc.set_linked("zz", on).await.unwrap_err();
        assert_eq!(e.code, Code::UnknownHost);
    }
    assert_eq!(rig.conns.take_log(), []);
}

#[tokio::test]
async fn a_failed_mint_changes_nothing() {
    let rig = paired().await;
    rig.conns.fail("mint", "local_only");
    let (file, changes) = (rig.file(), rig.changes());
    let e = rig.svc.set_linked("d1", true).await.unwrap_err();
    assert_eq!(e.code, Code::LinkFailed);
    assert!(e.message.contains("(local_only)"), "{}", e.message);
    assert_eq!(rig.conns.take_log(), [mint_named("Skein desktop")]);
    assert_eq!((rig.file(), rig.changes()), (file, changes));
    assert_no_token(&rig, Some(&e));
}

#[tokio::test]
async fn a_failed_save_revokes_the_new_credential() {
    for revoke_error in [None, Some("timeout")] {
        let rig = paired().await;
        // A directory where the temporary file goes: the save cannot work.
        std::fs::create_dir(rig.dir.path().join("hosts.json.tmp")).unwrap();
        if let Some(error) = revoke_error {
            rig.conns.fail("revoke", error);
        }
        let file = rig.file();

        let e = rig.svc.set_linked("d1", true).await.unwrap_err();

        assert_eq!(e.code, Code::StoreFailed);
        assert_eq!(
            rig.conns.take_log(),
            [mint_named("Skein desktop"), revoke_of("cred-d1-1")]
        );
        assert_eq!(rig.file(), file);
        assert_no_token(&rig, Some(&e));
    }
}

#[tokio::test]
async fn a_link_the_local_daemon_refuses_revokes_the_credential() {
    let rig = paired().await;
    // Free text is not quoted back, so a token in it goes nowhere.
    rig.conns
        .fail("link", &format!("cannot store {PEER_TOKEN}"));
    let changes = rig.changes();

    let e = rig.svc.set_linked("d1", true).await.unwrap_err();

    assert_eq!(e.code, Code::LinkFailed);
    let log = rig.conns.take_log();
    assert_eq!(log.len(), 3, "{log:?}");
    assert!(matches!(log[1], Call::Link(_)));
    assert_eq!(log[2], revoke_of("cred-d1-1"));
    assert_eq!(saved_ids(&rig), (None, None));
    assert!(!rig.svc.list().unwrap()[0].revoke_pending);
    assert!(rig.changes() > changes);
    assert_no_token(&rig, Some(&e));
}

#[tokio::test]
async fn a_failed_link_with_a_failed_revoke_leaves_it_pending() {
    let rig = paired().await;
    rig.conns.fail("link", "timeout");
    rig.conns.fail("revoke", "timeout");

    let e = rig.svc.set_linked("d1", true).await.unwrap_err();

    assert_eq!(e.code, Code::LinkFailed);
    assert_eq!(saved_ids(&rig), (None, Some("cred-d1-1".into())));
    assert!(rig.svc.list().unwrap()[0].revoke_pending);
    assert_no_token(&rig, Some(&e));

    rig.conns.heal();
    rig.conns.take_log();
    rig.svc.on_host_connected("d1").await;
    assert_eq!(rig.conns.take_log(), [revoke_of("cred-d1-1")]);
    assert_eq!(saved_ids(&rig), (None, None));
}

#[test]
fn a_file_without_the_link_fields_loads_and_they_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let old = format!(
        r#"{{"hosts":[{{"daemonId":"d1","name":"n","address":"a","port":1,
            "keyHash":"{}","deviceId":"v","enabled":true}}]}}"#,
        key()
    );
    std::fs::write(store::file_path(dir.path()), old).unwrap();
    let mut list = store::load(dir.path()).unwrap();
    let entry = list.get_mut("d1").unwrap();
    assert_eq!(entry.peer_credential_id, None);
    assert_eq!(entry.pending_revoke, None);

    store::save(dir.path(), &list).unwrap();
    let raw = std::fs::read_to_string(store::file_path(dir.path())).unwrap();
    assert!(!raw.contains("peerCredentialId") && !raw.contains("pendingRevoke"));

    let entry = list.get_mut("d1").unwrap();
    entry.peer_credential_id = Some("c1".into());
    entry.pending_revoke = Some("c0".into());
    store::save(dir.path(), &list).unwrap();
    let raw = std::fs::read_to_string(store::file_path(dir.path())).unwrap();
    assert!(raw.contains("\"peerCredentialId\": \"c1\""), "{raw}");
    assert!(raw.contains("\"pendingRevoke\": \"c0\""), "{raw}");
    assert_eq!(store::load(dir.path()).unwrap(), list);
}
