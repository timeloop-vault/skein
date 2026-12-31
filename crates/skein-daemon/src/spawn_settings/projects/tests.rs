use serde_json::json;
use skein_proto::rooms::RepoIdentity;
use tempfile::TempDir;

use super::*;
use crate::spawn_env::lookups::spawn_settings_store;
use crate::spawn_env::state::SpawnEnvState;
use crate::spawn_settings::{file_path, load, save};

fn room(repo_root: Option<&str>, cwd: Option<&str>) -> Room {
    serde_json::from_value(json!({
        "id": "r", "name": "r", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "",
        "repoRoot": repo_root, "cwd": cwd,
    }))
    .unwrap()
}

fn project(signoff_required: Option<bool>) -> ProjectSettings {
    ProjectSettings {
        signoff_required,
        name: None,
    }
}

/// A room with a repo identity of `roots`.
fn repo_room(repo_root: &str, roots: &[&str]) -> Room {
    let mut r = room(Some(repo_root), None);
    r.repo_identity = Some(RepoIdentity {
        root_commits: roots.iter().map(|&s| s.to_owned()).collect(),
        origin_url: None,
    });
    r
}

fn settings(default: bool, key: &str, value: Option<bool>) -> SpawnSettings {
    SpawnSettings {
        signoff_required: default,
        projects: [(key.to_owned(), project(value))].into(),
        ..SpawnSettings::default()
    }
}

#[test]
fn an_old_settings_file_requires_a_signoff_and_names_no_project() {
    let dir = TempDir::new().unwrap();
    std::fs::write(file_path(dir.path()), r#"{"schema":1}"#).unwrap();
    let (s, degraded) = load(dir.path());
    assert!(degraded.is_none());
    assert!(s.signoff_required);
    assert!(s.projects.is_empty());
}

#[test]
fn the_keys_round_trip() {
    let dir = TempDir::new().unwrap();
    let mut s = settings(false, "root:abc", Some(true));
    s.projects.get_mut("root:abc").unwrap().name = Some("skein".to_owned());
    save(dir.path(), &s).unwrap();
    assert_eq!(load(dir.path()).0, s);
    let raw = std::fs::read_to_string(file_path(dir.path())).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(raw["signoffRequired"], json!(false));
    assert_eq!(
        raw["projects"],
        json!({"root:abc": {"signoffRequired": true, "name": "skein"}})
    );
    assert_eq!(
        serde_json::to_value(ProjectSettings::default()).unwrap(),
        json!({})
    );
}

#[test]
fn an_override_beats_the_default_in_both_directions() {
    let r = room(Some("/p"), None);
    for default in [true, false] {
        assert_eq!(
            signoff_required(&settings(default, "path:/p", None), &r),
            default
        );
        assert_eq!(
            signoff_required(&settings(default, "path:/other", Some(!default)), &r),
            default
        );
        for over in [true, false] {
            assert_eq!(
                signoff_required(&settings(default, "path:/p", Some(over)), &r),
                over
            );
        }
    }
}

#[test]
fn without_an_identity_the_key_is_the_repo_root_then_the_folder() {
    for r in [room(Some("/p"), Some("/wt")), repo_room("/p", &[])] {
        assert_eq!(project_keys(&r), ["path:/p"]);
    }
    assert_eq!(project_keys(&room(None, Some("/wt"))), ["path:/wt"]);
    assert_eq!(project_keys(&room(Some(""), Some("/wt"))), ["path:/wt"]);
    for r in [room(None, None), room(Some(""), Some(""))] {
        assert_eq!(project_keys(&r), Vec::<String>::new());
        assert!(!signoff_required(&settings(false, "path:", Some(true)), &r));
    }
}

#[test]
fn an_on_by_folder_survives_gaining_an_identity() {
    let s = settings(false, "path:/p", Some(true));
    assert!(signoff_required(&s, &room(Some("/p"), None)));
    assert!(signoff_required(&s, &repo_room("/p", &["abc"])));
}

#[test]
fn an_on_by_folder_beats_an_off_by_root() {
    let mut s = settings(false, "root:abc", Some(false));
    s.projects.insert("path:/p".to_owned(), project(Some(true)));
    assert!(signoff_required(&s, &repo_room("/p", &["abc"])));
}

#[test]
fn an_off_by_folder_does_not_carry_over_to_an_identity() {
    let r = repo_room("/p", &["abc"]);
    assert_eq!(project_keys(&r), ["root:abc"]);
    assert!(signoff_required(
        &settings(true, "path:/p", Some(false)),
        &r
    ));
}

#[test]
fn clones_and_forks_share_the_override() {
    let s = settings(true, "root:abc", Some(false));
    assert!(!signoff_required(&s, &repo_room("/clone", &["abc"])));
    assert!(!signoff_required(&s, &repo_room("/other/clone", &["abc"])));
    assert!(!signoff_required(&s, &repo_room("/fork", &["abc"])));
}

#[test]
fn any_shared_root_applies_and_required_wins_a_disagreement() {
    let mut s = settings(true, "root:b", Some(false));
    let both = repo_room("/p", &["a", "b"]);
    assert_eq!(project_keys(&both), ["root:a", "root:b"]);
    assert!(!signoff_required(&s, &both));
    assert!(!signoff_required(&s, &repo_room("/q", &["b", "c"])));

    for default in [true, false] {
        s.signoff_required = default;
        s.projects.insert("root:a".to_owned(), project(Some(true)));
        assert!(signoff_required(&s, &both));
    }
}

#[test]
fn a_save_keeps_unsent_keys_and_replaces_sent_ones() {
    let dir = TempDir::new().unwrap();
    let st = SpawnEnvState {
        data_dir: dir.path().to_path_buf(),
        settings: parking_lot::RwLock::new(settings(false, "path:/p", Some(true))),
        degraded: parking_lot::RwLock::new(None),
    };
    let save = |raw: serde_json::Value| {
        let sent = SentKeys::of(&raw);
        spawn_settings_store(&st, serde_json::from_value(raw).unwrap(), sent).unwrap()
    };

    let kept = save(json!({}));
    assert!(!kept.signoff_required);
    assert_eq!(
        kept.projects,
        settings(false, "path:/p", Some(true)).projects
    );
    assert_eq!(load(dir.path()).0, kept);

    let replaced = save(json!({"signoffRequired": true, "projects": {}}));
    assert!(replaced.signoff_required);
    assert!(replaced.projects.is_empty());
    assert_eq!(load(dir.path()).0, replaced);
}
