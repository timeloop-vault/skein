//! The spawn's write-back is field-level (#755): a client edit made while a
//! spawn is in flight, or after it, is not lost, and neither is the id the
//! spawn minted. Before #755 the write-back put the whole record it had read
//! before the spawn, which erased any client edit made in between.
//!
//! The rooms-changed event's origin is not asserted: the fixture's event sink
//! discards events.

use serde_json::json;
use skein_proto::rooms::OpencodeVersion;

use super::super::record::{self, SESSION_REPORT_ORIGIN, SessionReport};
use super::*;
use crate::harness_kind::HarnessKind;
use crate::pty::command::PtySpawnResult;
use crate::spawn_env::lookups::OpencodeVersionDto;

fn claude_fx(session: Option<&str>) -> Fx {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness(
            "h1",
            "claude",
            Some(vec!["claude".to_owned()]),
            session,
        )],
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
    fx
}

fn stored(fx: &Fx) -> Harness {
    fx.daemon.rooms.harness_record("r1", "h1").unwrap()
}

/// Run `hook` while the spawn of `h1` is in flight (gate held, no entry yet).
fn mid_spawn(fx: &Fx, hook: impl Fn() + Send + Sync + 'static) {
    fx.runner()
        .pause_points
        .lock()
        .insert("before_spawn", Arc::new(hook));
}

/// A client edit of `h1`: a `PatchHarness` of `fields` at the revision the
/// store holds now. Returns the refusals' reasons (empty when it landed).
fn patch(store: &crate::room_store::RoomStore, fields: serde_json::Value) -> Vec<String> {
    use skein_proto::room_commands::RoomCommand;
    let serde_json::Value::Object(fields) = fields else {
        panic!("fields must be an object");
    };
    let expected_revision = store
        .rooms()
        .into_iter()
        .find(|r| r.id == "r1")
        .unwrap()
        .revision;
    let out = store
        .execute(
            "client",
            vec![RoomCommand::PatchHarness {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                expected_revision,
                fields,
            }],
        )
        .unwrap();
    out.refused.into_iter().map(|r| r.reason).collect()
}

#[test]
fn a_client_edit_during_a_spawn_survives_the_write_back() {
    let fx = claude_fx(None);
    let store = Arc::clone(&fx.daemon.rooms);
    mid_spawn(&fx, move || {
        let refused = patch(&store, json!({"name": "renamed", "agent": "reviewer"}));
        assert!(refused.is_empty(), "{refused:?}");
    });
    fx.ensure(false, None).unwrap();
    let h = stored(&fx);
    // Failed before #755: the whole-record write-back restored the old name.
    assert_eq!(h.name, "renamed");
    assert_eq!(h.agent.as_deref(), Some("reviewer"));
    let argv = fx.runner().spawned_argv().pop().unwrap();
    assert_eq!(h.session_id.as_deref(), Some(argv[2].as_str()));
}

#[test]
fn a_client_edit_after_the_write_back_keeps_the_minted_id() {
    let fx = claude_fx(None);
    assert_eq!(stored(&fx).session_id, None);
    fx.ensure(false, None).unwrap();
    let minted = stored(&fx).session_id.expect("an id was minted");

    let refused = patch(&fx.daemon.rooms, json!({"name": "client name"}));
    assert!(refused.is_empty(), "{refused:?}");

    let h = stored(&fx);
    assert_eq!(h.session_id.as_deref(), Some(minted.as_str()));
    assert_eq!(h.name, "client name");
}

#[test]
fn a_session_recorded_during_the_spawn_wins_over_the_spawns_own() {
    let fx = claude_fx(None);
    let store = Arc::clone(&fx.daemon.rooms);
    mid_spawn(&fx, move || {
        let changed = record::report_session(
            &store,
            "r1",
            "h1",
            SessionReport::Replace {
                session_id: "newer".to_owned(),
            },
        )
        .unwrap();
        assert!(changed);
    });
    fx.ensure(false, None).unwrap();
    assert_eq!(stored(&fx).session_id.as_deref(), Some("newer"));
}

fn spawn_result(version: Option<OpencodeVersionDto>) -> PtySpawnResult {
    PtySpawnResult {
        id: "pty".to_owned(),
        injected: false,
        hermes_hooks: false,
        mouse_clicks_disabled: false,
        env_profile: None,
        sidecar_generation: None,
        opencode_version: version,
        session_id: None,
        opencode_port: None,
        spawned_at_ms: None,
        session_dropped: false,
        session_notice: None,
    }
}

#[test]
fn the_opencode_version_lands_and_a_mid_spawn_rename_survives() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness("h1", "opencode", Some(shell_cmd()), Some("s"))],
    ));
    // What the spawn read, then a client rename before the write-back.
    let before = stored(&fx);
    let refused = patch(&fx.daemon.rooms, json!({"name": "renamed"}));
    assert!(refused.is_empty(), "{refused:?}");

    record::write_back(
        &fx.daemon.rooms,
        "r1",
        "h1",
        HarnessKind::Opencode,
        &spawn_result(Some(OpencodeVersionDto {
            major: 2,
            version: "2.0.1".to_owned(),
        })),
        Some("s"),
        Some("s"),
        before.opencode_version.as_ref(),
    );
    let h = stored(&fx);
    assert_eq!(h.name, "renamed");
    assert_eq!(h.session_id.as_deref(), Some("s"));
    assert_eq!(
        h.opencode_version,
        Some(OpencodeVersion {
            major: 2,
            version: "2.0.1".to_owned()
        })
    );
}

fn report(fx: &Fx, r: SessionReport) -> Result<bool, String> {
    record::report_session(&fx.daemon.rooms, "r1", "h1", r)
}

fn id(s: &str) -> String {
    s.to_owned()
}

#[test]
fn a_capture_sets_an_empty_record_but_never_overwrites() {
    let fx = claude_fx(None);
    assert_eq!(
        report(
            &fx,
            SessionReport::Capture {
                session_id: id("a")
            }
        ),
        Ok(true)
    );
    assert_eq!(stored(&fx).session_id.as_deref(), Some("a"));
    assert_eq!(
        report(
            &fx,
            SessionReport::Capture {
                session_id: id("b")
            }
        ),
        Ok(false)
    );
    assert_eq!(stored(&fx).session_id.as_deref(), Some("a"));
}

#[test]
fn a_blank_id_is_ignored() {
    let fx = claude_fx(Some("keep"));
    assert_eq!(
        report(
            &fx,
            SessionReport::Replace {
                session_id: id("  ")
            }
        ),
        Ok(false)
    );
    assert_eq!(
        report(&fx, SessionReport::Capture { session_id: id("") }),
        Ok(false)
    );
    assert_eq!(stored(&fx).session_id.as_deref(), Some("keep"));
}

#[test]
fn a_replace_overwrites_and_a_clear_removes() {
    let fx = claude_fx(Some("old"));
    assert_eq!(
        report(
            &fx,
            SessionReport::Replace {
                session_id: id("new")
            }
        ),
        Ok(true)
    );
    assert_eq!(stored(&fx).session_id.as_deref(), Some("new"));
    assert_eq!(report(&fx, SessionReport::Clear), Ok(true));
    assert_eq!(stored(&fx).session_id, None);
}

#[test]
fn a_report_for_an_unknown_harness_changes_nothing() {
    let fx = claude_fx(None);
    let r = record::report_session(
        &fx.daemon.rooms,
        "r1",
        "nope",
        SessionReport::Replace {
            session_id: id("x"),
        },
    );
    assert_eq!(r, Ok(false));
    assert_eq!(SESSION_REPORT_ORIGIN, "daemon-session");
}

#[test]
fn write_back_keeps_a_newer_id_over_a_non_blank_stored_one() {
    let fx = claude_fx(Some("old"));
    assert_eq!(
        report(
            &fx,
            SessionReport::Replace {
                session_id: id("newer")
            }
        ),
        Ok(true)
    );
    record::write_back(
        &fx.daemon.rooms,
        "r1",
        "h1",
        HarnessKind::Claude,
        &spawn_result(None),
        Some("spawned"),
        Some("old"),
        None,
    );
    assert_eq!(stored(&fx).session_id.as_deref(), Some("newer"));
}

#[test]
fn a_mid_spawn_client_patch_cannot_set_the_session_id_or_version() {
    let fx = claude_fx(None);
    let store = Arc::clone(&fx.daemon.rooms);
    mid_spawn(&fx, move || {
        let refused = patch(&store, json!({"sessionId": "client-sid"}));
        assert_eq!(refused, ["owned_field"]);
        let refused = patch(
            &store,
            json!({"opencodeVersion": {"major": 9, "version": "9.9.9"}}),
        );
        assert_eq!(refused, ["owned_field"]);
    });
    fx.ensure(false, None).unwrap();
    let h = stored(&fx);
    let argv = fx.runner().spawned_argv().pop().unwrap();
    assert_eq!(h.session_id.as_deref(), Some(argv[2].as_str()));
    assert_ne!(h.session_id.as_deref(), Some("client-sid"));
    assert_eq!(h.opencode_version, None, "not the client's");
}

/// #679: a dropped id is replaced by the fresh v2 one, or cleared on v1.
#[test]
fn a_dropped_session_is_replaced_or_cleared_by_the_write_back() {
    for fresh in [Some("ses_fresh"), None] {
        let fx = Fx::new();
        fx.create(room(
            "r1",
            &fx.work,
            vec![harness(
                "h1",
                "opencode",
                Some(shell_cmd()),
                Some("ses_old"),
            )],
        ));
        let before = stored(&fx);
        let spawn = PtySpawnResult {
            session_id: fresh.map(str::to_owned),
            session_dropped: true,
            ..spawn_result(None)
        };
        record::write_back(
            &fx.daemon.rooms,
            "r1",
            "h1",
            HarnessKind::Opencode,
            &spawn,
            spawn.session_id.as_deref(),
            Some("ses_old"),
            before.opencode_version.as_ref(),
        );
        assert_eq!(stored(&fx).session_id.as_deref(), fresh);
    }
}
