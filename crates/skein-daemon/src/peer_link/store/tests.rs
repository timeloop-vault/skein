use std::fs;
use std::path::{Path, PathBuf};

use skein_proto::request::PeerLink;

use super::{BAD_PEER_FILE, Loaded, PEERS_DIR, PeerRecord, PeerStore, SELF_LINK};

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const OTHER: &str = "bbbbbbbb-0000-4000-8000-000000000003";
const TOKEN: &str = "sEcReT-peer-token";

fn link() -> PeerLink {
    PeerLink {
        daemon_id: PEER.into(),
        address: "host.example".into(),
        port: 7443,
        key_hash: "ab".repeat(32),
        token: TOKEN.into(),
        label: "build box".into(),
    }
}

fn record(id: &str) -> PeerRecord {
    let mut l = link();
    l.daemon_id = id.into();
    PeerRecord::from_link(l, OWN, 42).unwrap()
}

fn file_of(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join(PEERS_DIR).join(format!("{id}.json"))
}

fn bad(id: &str, reason: &'static str) -> Loaded {
    Loaded::Bad {
        daemon_id: id.into(),
        reason,
    }
}

#[cfg(unix)]
fn assert_owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
}

#[cfg(windows)]
fn assert_owner_only(path: &Path) {
    assert!(skein_pipe::file_is_owner_only(path).unwrap());
}

/// Replaces the file by a normally created one (wider access), same bytes.
fn loosen(path: &Path) {
    let bytes = fs::read(path).unwrap();
    fs::remove_file(path).unwrap();
    fs::write(path, &bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
}

#[test]
fn a_saved_record_loads_back_owner_only_also_after_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    let mut r = record(PEER);
    store.save(&r).unwrap();
    assert_owner_only(&file_of(dir.path(), PEER));
    assert_eq!(store.load_all(OWN).0, [Loaded::Record(r.clone())]);

    r.rooms_allowed = true;
    r.enabled = false;
    store.save(&r).unwrap();
    assert_owner_only(&file_of(dir.path(), PEER));
    assert_eq!(store.load_all(OWN).0, [Loaded::Record(r)]);
    let json = fs::read_to_string(file_of(dir.path(), PEER)).unwrap();
    assert!(json.contains("\"daemonId\"") && json.contains("\"roomsAllowed\""));
}

#[test]
fn missing_switches_default_to_rooms_off_and_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    store.save(&record(PEER)).unwrap();
    let path = file_of(dir.path(), PEER);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("roomsAllowed");
    object.remove("enabled");
    // Writing in place keeps the file's permissions.
    fs::write(&path, json.to_string()).unwrap();
    let Loaded::Record(r) = store.load_all(OWN).0.remove(0) else {
        panic!("not loaded");
    };
    assert!(!r.rooms_allowed && r.enabled);
}

#[test]
fn from_link_refuses_with_a_code() {
    let refused = |edit: &dyn Fn(&mut PeerLink)| {
        let mut l = link();
        edit(&mut l);
        PeerRecord::from_link(l, OWN, 0).unwrap_err()
    };
    for id in ["", "nope", "../evil", "..\\evil"] {
        assert_eq!(refused(&|l| l.daemon_id = id.into()), "invalid_id");
    }
    assert_eq!(refused(&|l| l.daemon_id = OWN.to_uppercase()), SELF_LINK);
    for address in [
        "",
        " ",
        "a b",
        "https://h",
        "h/x",
        "h:1",
        "u@h",
        "[::1]:2",
        "[x]",
    ] {
        assert_eq!(
            refused(&|l| l.address = address.into()),
            "invalid_link",
            "{address}"
        );
    }
    assert_eq!(refused(&|l| l.port = 0), "invalid_link");
    for hash in ["ab".repeat(31), "AB".repeat(32), "zz".repeat(32)] {
        assert_eq!(refused(&|l| l.key_hash.clone_from(&hash)), "invalid_link");
    }
    for token in ["", "a\nb", "a\0b", "tök"] {
        assert_eq!(refused(&|l| l.token = token.into()), "invalid_link");
    }
}

#[test]
fn from_link_normalizes_and_builds_the_endpoint() {
    let mut l = link();
    l.daemon_id = PEER.to_uppercase();
    l.address = "[::1]".into();
    l.label = "\u{202e}\n ".into();
    let r = PeerRecord::from_link(l, OWN, 7).unwrap();
    assert_eq!(r.daemon_id, PEER);
    assert_eq!(r.address, "::1");
    assert_eq!(r.label, "daemon");
    assert!(!r.rooms_allowed && r.enabled);
    assert_eq!(r.changed_ms, 7);
    assert_eq!(r.endpoint().addr, "[::1]:7443");
    assert_eq!(r.endpoint().token, TOKEN);
    assert_eq!(record(PEER).endpoint().addr, "host.example:7443");
}

#[test]
fn each_bad_file_is_reported_and_hides_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    let ids: Vec<String> = (1..=6)
        .map(|n| format!("cccccccc-0000-4000-8000-00000000000{n}"))
        .collect();
    for id in ids.iter().map(String::as_str).chain([OTHER, OWN]) {
        let mut r = record(PEER);
        r.daemon_id = id.into();
        store.save(&r).unwrap();
    }
    let rewrite = |id: &str, from: &str, to: &str| {
        let path = file_of(dir.path(), id);
        let text = fs::read_to_string(&path).unwrap().replace(from, to);
        fs::write(path, text).unwrap();
    };
    // Unparseable, another id inside, invalid fields, readable by others.
    fs::write(file_of(dir.path(), &ids[0]), "{ not json").unwrap();
    rewrite(&ids[1], &ids[1], OTHER);
    rewrite(&ids[2], "7443", "0");
    rewrite(&ids[3], TOKEN, "");
    loosen(&file_of(dir.path(), &ids[4]));
    fs::remove_file(file_of(dir.path(), &ids[5])).unwrap();
    fs::create_dir(file_of(dir.path(), &ids[5])).unwrap();

    let mut good = record(PEER);
    good.daemon_id = OTHER.into();
    let mut expected = vec![bad(OWN, SELF_LINK), Loaded::Record(good)];
    expected.extend(ids.iter().map(|id| bad(id, BAD_PEER_FILE)));
    expected.sort_by(|a, b| a.daemon_id().cmp(b.daemon_id()));
    assert_eq!(store.load_all(OWN).0, expected);
}

#[test]
fn temp_files_are_deleted_and_other_names_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    assert_eq!(store.load_all(OWN).0, []);
    assert!(!dir.path().join(PEERS_DIR).exists());

    store.save(&record(PEER)).unwrap();
    let peers = dir.path().join(PEERS_DIR);
    let leftover = peers.join(format!("{OTHER}.json.tmp"));
    fs::write(&leftover, TOKEN).unwrap();
    let ignored = [
        "notes.txt".to_string(),
        "x.json".to_string(),
        format!("{}.json", OTHER.to_uppercase()),
    ];
    for name in &ignored {
        fs::write(peers.join(name), "{}").unwrap();
    }
    assert_eq!(store.load_all(OWN).0, [Loaded::Record(record(PEER))]);
    assert!(!leftover.exists());
    assert!(ignored.iter().all(|n| peers.join(n).exists()));
}

#[test]
fn delete_removes_the_file_and_traversal_ids_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    store.delete(PEER).unwrap();
    store.save(&record(PEER)).unwrap();
    let outside = dir.path().join("keep.json");
    fs::write(&outside, "x").unwrap();
    for id in ["../keep", "..\\keep", "", "keep"] {
        let kind = std::io::ErrorKind::InvalidInput;
        assert_eq!(store.delete(id).unwrap_err().kind(), kind);
        let mut r = record(PEER);
        r.daemon_id = id.into();
        assert_eq!(store.save(&r).unwrap_err().kind(), kind);
    }
    assert!(outside.exists());
    store.delete(PEER).unwrap();
    assert!(!file_of(dir.path(), PEER).exists());
}

#[test]
fn the_token_is_in_no_debug_output_and_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = PeerStore::new(dir.path());
    let mut r = record(PEER);
    assert!(!format!("{r:?}").contains(TOKEN));
    assert!(!format!("{:?}", r.endpoint()).contains(TOKEN));
    assert!(!format!("{:?}", Loaded::Record(r.clone())).contains(TOKEN));

    let mut l = link();
    l.port = 0;
    let refusal = PeerRecord::from_link(l, OWN, 0).unwrap_err();
    assert!(!refusal.contains(TOKEN));

    r.daemon_id = "bad".into();
    assert!(!store.save(&r).unwrap_err().to_string().contains(TOKEN));

    // A parse error that would quote the token stays out of `Bad`.
    store.save(&record(PEER)).unwrap();
    let path = file_of(dir.path(), PEER);
    fs::write(&path, format!("{{\"port\": \"{TOKEN}\"}}")).unwrap();
    let (loaded, _) = store.load_all(OWN);
    assert_eq!(loaded, [bad(PEER, BAD_PEER_FILE)]);
    assert!(!format!("{loaded:?}").contains(TOKEN));
}
