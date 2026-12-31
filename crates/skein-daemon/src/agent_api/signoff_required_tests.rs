//! The "sign-off not required" setting, as `review_status`, `get_room` and
//! `close_room` see it.

use std::sync::Arc;

use tempfile::TempDir;

use super::close_room_tests::room_created_by;
use super::mcp;
use super::review_tests::{commit_file, git_repo_with_commit};
use super::state::AgentApiState;
use super::tests::{
    Fixture, agent_api_state_with_room_records, caller_for, fixture, harness, room,
};
use super::verbs::{self, VerbError};
use crate::db::{Database, Room};
use crate::spawn_env::state::SpawnEnvState;
use crate::spawn_settings::{ProjectSettings, SpawnSettings};

const CALLER_PROJECT: &str = "/caller/project";

/// `(default, the target project's override, what the target then requires)`.
type Case = (bool, Option<bool>, bool);

const CASES: [Case; 4] = [
    (true, None, true),
    (false, None, false),
    (true, Some(false), false),
    (false, Some(true), true),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Signoff {
    Missing,
    Stale,
    Current,
}

const SIGNOFFS: [Signoff; 3] = [Signoff::Missing, Signoff::Stale, Signoff::Current];

struct Setup {
    f: Fixture,
    state: AgentApiState,
    cwd: String,
    _tmp: TempDir,
}

fn set_settings(state: &mut AgentApiState, settings: SpawnSettings) {
    state.spawn_env = Some(Arc::new(SpawnEnvState {
        data_dir: std::path::PathBuf::new(),
        settings: parking_lot::RwLock::new(settings),
        degraded: parking_lot::RwLock::new(None),
    }));
}

/// The caller's project overrides the opposite of what the target requires,
/// so reading the wrong room's setting fails.
fn settings(cwd: &str, (default, over, required): Case) -> SpawnSettings {
    let project = |signoff_required| ProjectSettings {
        signoff_required: Some(signoff_required),
        name: None,
    };
    let mut settings = SpawnSettings {
        signoff_required: default,
        ..SpawnSettings::default()
    };
    settings
        .projects
        .insert(format!("path:{CALLER_PROJECT}"), project(!required));
    if let Some(value) = over {
        settings
            .projects
            .insert(format!("path:{cwd}"), project(value));
    }
    settings
}

fn caller_room() -> Room {
    let mut r = room("r1", vec![harness("h1", "claude", "main")]);
    r.repo_root = Some(CALLER_PROJECT.to_owned());
    r
}

/// `r1`, and the room `r2` it created, in a git worktree.
fn setup(signoff: Signoff, case: Case) -> Setup {
    let f = fixture();
    let tmp = TempDir::new().unwrap();
    let cwd = tmp.path().to_str().unwrap().to_owned();
    git_repo_with_commit(tmp.path());
    let mut target = room_created_by("r2", vec![harness("h2", "claude", "main")], "r1");
    target.cwd = Some(cwd.clone());
    target.repo_root = Some(cwd.clone());
    let (mut state, _store) = agent_api_state_with_room_records(&f, vec![caller_room(), target]);
    if signoff != Signoff::Missing {
        let note = Some("ok");
        crate::review_surface::signoff::set_impl(&f.db, "r2", &cwd, true, note, 1_000).unwrap();
    }
    if signoff == Signoff::Stale {
        commit_file(tmp.path(), "b.txt", "more\n", "feat: more");
    }
    set_settings(&mut state, settings(&cwd, case));
    Setup {
        f,
        state,
        cwd,
        _tmp: tmp,
    }
}

#[tokio::test]
async fn review_status_and_get_room_report_the_targets_requirement() {
    for case in CASES {
        for signoff in SIGNOFFS {
            let s = setup(signoff, case);
            let required = case.2;
            let caller = caller_for(&s.f.db, "r2", Some("h2"));
            let status = verbs::review_status(&s.f.db, &caller, &s.state.spawn_settings()).unwrap();
            let status = serde_json::to_value(status).unwrap();
            let at = format!("{case:?} {signoff:?} {status}");

            assert_eq!(status["required"], required, "{at}");
            assert!(status["head_sha"].is_string(), "{at}");
            assert_eq!(status["unresolved_count"], 0, "{at}");
            let current = required && signoff == Signoff::Current;
            assert_eq!(status["approved"], current, "{at}");
            let stale = required && signoff == Signoff::Stale;
            assert_eq!(status["stale"], stale, "{at}");
            let reported = required && signoff != Signoff::Missing;
            for key in ["approved_sha", "approved_ms", "note"] {
                assert_eq!(status.get(key).is_some(), reported, "{key}: {at}");
            }
            if !required {
                assert!(status.get("commits_since_signoff").is_none(), "{at}");
                let guidance = status["guidance"].as_str().unwrap();
                assert!(guidance.contains("This is not an approval"), "{at}");
            }

            let args = verbs::GetRoomArgs {
                room: "r2".to_owned(),
            };
            let out = verbs::get_room(&s.state, &args).await.unwrap();
            assert_eq!(serde_json::to_value(out.signoff).unwrap(), status, "{at}");
        }
    }
}

#[tokio::test]
async fn review_status_uses_the_default_for_a_room_with_no_record() {
    let s = setup(Signoff::Missing, (false, None, false));
    let mut caller = caller_for(&s.f.db, "r2", Some("h2"));
    caller.room_id = "ghost".to_owned();
    assert_eq!(caller.cwd.as_deref(), Some(s.cwd.as_str()));
    let status = verbs::review_status(&s.f.db, &caller, &s.state.spawn_settings()).unwrap();
    assert!(!status.required);
}

/// `close_room` as `r1`.
async fn close(state: &AgentApiState, db: &Database, target: &str) -> Result<(), VerbError> {
    let caller = caller_for(db, "r1", Some("h1"));
    let args = verbs::CloseRoomArgs {
        room: target.to_owned(),
    };
    verbs::close_room(state, &caller, &args, true)
        .await
        .map(|_| ())
}

#[tokio::test]
async fn close_room_needs_a_signoff_only_when_the_target_requires_one() {
    for case in CASES {
        for signoff in SIGNOFFS {
            let s = setup(signoff, case);
            let result = close(&s.state, &s.f.db, "r2").await;
            let at = format!("{case:?} {signoff:?} {result:?}");
            let code = match (case.2, signoff) {
                (true, Signoff::Missing) => Some("not_signed_off:"),
                (true, Signoff::Stale) => Some("stale_signoff:"),
                _ => None,
            };
            match code {
                Some(code) => assert!(
                    matches!(&result, Err(VerbError::Refused(m)) if m.starts_with(code)),
                    "{at}"
                ),
                None => assert!(result.is_ok(), "{at}"),
            }
        }
    }
}

#[tokio::test]
async fn close_room_without_the_requirement_keeps_every_other_check() {
    let f = fixture();
    let mut archived = room_created_by("done", vec![], "r1");
    archived.archived = Some(1);
    let (mut state, _store) = agent_api_state_with_room_records(
        &f,
        vec![
            caller_room(),
            room("other", vec![]),
            archived,
            room_created_by("bare", vec![], "r1"),
        ],
    );
    let off = SpawnSettings {
        signoff_required: false,
        ..SpawnSettings::default()
    };
    set_settings(&mut state, off);
    for (target, code) in [
        ("other", "not_creator:"),
        ("r1", "self:"),
        ("done", "archived:"),
    ] {
        let result = close(&state, &f.db, target).await;
        assert!(
            matches!(&result, Err(VerbError::Refused(m)) if m.starts_with(code)),
            "{target}: {result:?}"
        );
    }
    // No worktree: nothing to sign off, and nothing needs to.
    close(&state, &f.db, "bare").await.unwrap();
}

#[test]
fn no_tool_takes_or_changes_the_signoff_setting() {
    for spec in mcp::tool_specs() {
        let name = spec["name"].as_str().unwrap();
        assert!(!name.contains("setting"), "{name}");
        let args = spec["inputSchema"]["properties"].as_object();
        for arg in args.into_iter().flat_map(serde_json::Map::keys) {
            let arg = arg.to_lowercase().replace('_', "");
            assert!(
                !arg.contains("signoff") && !arg.contains("setting"),
                "{name}: {arg}"
            );
        }
    }
}
