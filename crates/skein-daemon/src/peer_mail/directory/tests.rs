use std::path::Path;

use skein_proto::request::PeerLink;

use super::*;
use crate::daemon::test_runtime;
use crate::db::Database;
use crate::event_sink::EventSink;
use crate::peer_link::Timings;

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";

struct Quiet;

impl EventSink for Quiet {
    fn emit_json(&self, _: &str, _: String) -> Result<(), String> {
        Ok(())
    }
}

/// Never started, so nothing is dialed.
fn directory(dir: &Path) -> PeerDirectory {
    let db = Arc::new(Database::open(&dir.join("skein.db")).unwrap());
    let links = PeerLinks::new(
        dir,
        OWN,
        Arc::new(Quiet),
        test_runtime(),
        Timings::default(),
    );
    PeerDirectory::new(Arc::new(links), Devices::new(db))
}

fn mint(directory: &PeerDirectory, name: &str, now: i64) {
    directory
        .devices
        .mint_peer(OWN, PEER, name, None, now)
        .unwrap();
}

fn link(directory: &PeerDirectory, label: &str) {
    let link = PeerLink {
        daemon_id: PEER.to_owned(),
        address: "127.0.0.1".to_owned(),
        port: 7,
        key_hash: "a".repeat(64),
        token: "token".to_owned(),
        label: label.to_owned(),
    };
    directory.links.link(link, 1).unwrap();
}

fn known(directory: &PeerDirectory) -> (bool, Option<String>) {
    (
        directory.is_linked(PEER).unwrap(),
        directory.label(PEER).unwrap(),
    )
}

#[test]
fn an_unknown_daemon_is_neither_linked_nor_named() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(known(&directory(dir.path())), (false, None));
}

#[test]
fn an_accepted_credential_links_until_revoked_and_keeps_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let d = directory(dir.path());
    mint(&d, "old name", 1);
    mint(&d, "new name", 2);
    assert_eq!(known(&d), (true, Some("new name".to_owned())));
    d.devices.revoke_peer(PEER, None, 3).unwrap();
    assert_eq!(known(&d), (false, Some("new name".to_owned())));
}

#[test]
fn a_dialed_link_counts_also_paused_and_names_first() {
    let dir = tempfile::tempdir().unwrap();
    let d = directory(dir.path());
    link(&d, "dialed");
    assert_eq!(known(&d), (true, Some("dialed".to_owned())));
    mint(&d, "credential", 1);
    d.links.set_enabled(PEER, false, 2).unwrap();
    assert_eq!(known(&d), (true, Some("dialed".to_owned())));
    d.links.unlink(PEER).unwrap();
    assert_eq!(known(&d), (true, Some("credential".to_owned())));
}

#[test]
fn unreadable_peer_files_do_not_read_as_unlinked() {
    let dir = tempfile::tempdir().unwrap();
    let peers = dir.path().join("peers");
    std::fs::write(&peers, "not a directory").unwrap();
    let d = directory(dir.path());
    assert!(d.is_linked(PEER).is_err());

    mint(&d, "credential", 1);
    assert!(d.is_linked(PEER).unwrap());
    d.devices.revoke_peer(PEER, None, 2).unwrap();
    assert!(d.is_linked(PEER).is_err());

    std::fs::remove_file(&peers).unwrap();
    link(&d, "dialed");
    assert!(d.is_linked(PEER).unwrap());
}

#[test]
fn the_badge_is_named_when_the_label_lookup_fails() {
    let dir = tempfile::tempdir().unwrap();
    let d = directory(dir.path());
    rusqlite::Connection::open(dir.path().join("skein.db"))
        .unwrap()
        .execute_batch("DROP TABLE peer_credentials")
        .unwrap();
    assert!(d.label(PEER).is_err());
    assert_eq!(d.badge_name(PEER), "another machine");
}

#[test]
fn linked_lists_each_daemon_once_dialed_ones_first() {
    const OTHER: &str = "0aaaaaaa-0000-4000-8000-000000000003";
    let dir = tempfile::tempdir().unwrap();
    let d = directory(dir.path());
    let listed = || d.linked().unwrap();
    let pair = |id: &str, label: &str| (id.to_owned(), label.to_owned());
    assert_eq!(listed(), []);

    mint(&d, "credential", 1);
    d.devices.mint_peer(OWN, OTHER, "other", None, 2).unwrap();
    assert_eq!(listed(), [pair(PEER, "credential"), pair(OTHER, "other")]);

    link(&d, "dialed");
    d.links.set_enabled(PEER, false, 3).unwrap();
    assert_eq!(listed(), [pair(PEER, "dialed"), pair(OTHER, "other")]);

    d.devices.revoke_peer(OTHER, None, 4).unwrap();
    d.links.unlink(PEER).unwrap();
    assert_eq!(listed(), [pair(PEER, "credential")]);
}
