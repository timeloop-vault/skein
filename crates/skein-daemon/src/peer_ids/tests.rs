use super::*;

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";

fn parse(arg: &str) -> Result<Target, String> {
    Target::parse(arg, OWN)
}

fn foreign(id: &str) -> Target {
    Target::Foreign {
        daemon_id: PEER.to_owned(),
        id: id.to_owned(),
    }
}

#[test]
fn a_bare_id_is_local_and_unchanged() {
    for id in ["sab12c", "h1", "", "My Room", "S1", "s123456"] {
        assert_eq!(parse(id), Ok(Target::Local(id.to_owned())), "{id}");
    }
}

#[test]
fn a_qualified_id_is_foreign_with_a_canonical_daemon_id() {
    assert_eq!(parse(&qualify(PEER, "sab12c")), Ok(foreign("sab12c")));
    assert_eq!(parse(&qualify(PEER, "h1")), Ok(foreign("h1")));
    let upper = qualify(&PEER.to_uppercase(), "s1");
    assert_eq!(parse(&upper), Ok(foreign("s1")));
}

#[test]
fn the_own_id_qualified_is_local() {
    for daemon in [OWN.to_owned(), OWN.to_uppercase()] {
        assert_eq!(
            parse(&qualify(&daemon, "Anything/goes")),
            Ok(Target::Local("Anything/goes".to_owned()))
        );
    }
}

#[test]
fn a_bad_qualified_id_is_invalid() {
    let bad = [
        "/".to_owned(),
        "/s1".to_owned(),
        "nodaemon/s1".to_owned(),
        qualify(PEER, ""),
        qualify(PEER, "s"),
        qualify(PEER, "s123456"),
        qualify(PEER, "sABC"),
        qualify(PEER, "S1"),
        qualify(PEER, "x1"),
        qualify(PEER, "s1/h1"),
        qualify(PEER, "s1 "),
    ];
    for arg in bad {
        assert_eq!(parse(&arg), Err("invalid_id".to_owned()), "{arg}");
    }
}

#[test]
fn room_and_harness_ids_have_their_own_prefix() {
    assert!(is_room_id("s0") && is_room_id("sz9a0b"));
    assert!(is_harness_id("h0") && is_harness_id("hz9a0b"));
    assert!(!is_room_id("h1") && !is_harness_id("s1"));
    for id in ["", "s", "s-1", "sé", "s123456"] {
        assert!(!is_room_id(id), "{id}");
    }
}

#[test]
fn a_message_id_is_a_uuid_in_one_spelling() {
    assert!(is_message_id(PEER));
    for id in [
        PEER.to_uppercase(),
        PEER.replace('-', ""),
        format!("{{{PEER}}}"),
        format!("urn:uuid:{PEER}"),
        "m1".to_owned(),
    ] {
        assert!(!is_message_id(&id), "{id}");
    }
}
