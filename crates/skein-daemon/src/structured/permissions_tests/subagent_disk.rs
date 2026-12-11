//! A permission request from a subagent, resolved against the transcript dir on disk.

use super::super::permission_seams::DiskSubagents;
use super::support::*;
use crate::harness_phase::ActivityPhase;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

/// A temp home with a session's subagents dir; returns the dir.
fn subagents_dir(home: &Path) -> std::path::PathBuf {
    let jsonl = skein_harness::claude::session_jsonl_path(home, "/work", "sess");
    let dir = skein_harness::claude::subagents_dir(&jsonl).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_agent(dir: &Path, id: &str, meta: Option<&str>) {
    std::fs::write(dir.join(format!("agent-{id}.jsonl")), "").unwrap();
    if let Some(meta) = meta {
        std::fs::write(dir.join(format!("agent-{id}.meta.json")), meta).unwrap();
    }
}

fn disk_fx(home: &TempDir) -> Fx {
    Fx::with_subagents(
        DiskSubagents::new(Some(home.path().to_path_buf())),
        Arc::default(),
    )
}

#[test]
fn a_subagent_found_on_disk_names_its_id_and_type_in_the_phase() {
    let home = TempDir::new().unwrap();
    let dir = subagents_dir(home.path());
    write_agent(
        &dir,
        "other",
        Some(r#"{"agentType":"explore","toolUseId":"toolu_other"}"#),
    );
    write_agent(
        &dir,
        "abc",
        Some(r#"{"agentType":"reviewer","description":"d","toolUseId":"toolu_parent"}"#),
    );
    let fx = disk_fx(&home);
    fx.request(json!(1), "Bash", Some("toolu_parent"));

    let a = fx.activity();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_agent_id.as_deref(), Some("abc"));
    assert_eq!(a.permission_agent_type.as_deref(), Some("reviewer"));
    let d = &fx.perms.pending(H)[0];
    assert_eq!(d.agent_id.as_deref(), Some("abc"));
    assert_eq!(d.agent_type.as_deref(), Some("reviewer"));
}

#[test]
fn a_subagent_that_cannot_be_resolved_leaves_the_agent_fields_empty() {
    let home = TempDir::new().unwrap();
    let dir = subagents_dir(home.path());
    // A transcript with no sidecar, and one whose sidecar names another use.
    write_agent(&dir, "nometa", None);
    write_agent(&dir, "abc", Some(r#"{"toolUseId":"toolu_parent"}"#));

    // No sidecar for the parent it names.
    let fx = disk_fx(&home);
    fx.request(json!(1), "Bash", Some("toolu_nometa"));
    assert_eq!(fx.activity().permission_agent_id, None);
    assert_eq!(fx.perms.pending(H)[0].agent_id, None);

    // No parent id at all, though a matching sidecar exists.
    let fx = disk_fx(&home);
    fx.request(json!(1), "Bash", None);
    assert_eq!(fx.activity().permission_agent_id, None);
    assert_eq!(fx.activity().permission_agent_type, None);

    // The sidecar has no agent type: the id still resolves, the type is empty.
    let fx = disk_fx(&home);
    fx.request(json!(1), "Bash", Some("toolu_parent"));
    assert_eq!(fx.activity().permission_agent_id.as_deref(), Some("abc"));
    assert_eq!(fx.activity().permission_agent_type, None);
}

#[test]
fn no_session_or_no_subagents_dir_resolves_nothing() {
    let home = TempDir::new().unwrap();
    // The session has never delegated: no subagents dir at all.
    let fx = disk_fx(&home);
    fx.request(json!(1), "Bash", Some("toolu_parent"));
    assert_eq!(fx.activity().permission_agent_id, None);
    assert_eq!(fx.activity().phase, ActivityPhase::Permission);

    // The harness has no session: the request is dropped (A1), nothing opens.
    let dir = subagents_dir(home.path());
    write_agent(&dir, "abc", Some(r#"{"toolUseId":"toolu_parent"}"#));
    let fx = disk_fx(&home);
    *fx.backend.session.lock() = None;
    fx.request(json!(1), "Bash", Some("toolu_parent"));
    assert_eq!(fx.activity().permission_agent_id, None);
    assert_ne!(fx.activity().phase, ActivityPhase::Permission);
}
