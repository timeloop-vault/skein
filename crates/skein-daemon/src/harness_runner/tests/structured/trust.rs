//! A structured start in a folder Claude has not been told to trust is refused
//! before the adapter runs (#1094). These put the real check back and point it
//! at a throwaway `CLAUDE_CONFIG_DIR`, set the way a user's extra env is.

use std::path::PathBuf;

use skein_proto::harness_update::HarnessUpdate;

use super::stream::{Seen, labels, watch};
use super::*;
use crate::spawn_settings::EnvVar;
use crate::structured::trust::session_folder_trust;

/// Panics if the runner gets as far as running anything of the adapter's.
struct NeverLauncher;

impl StructuredLauncher for NeverLauncher {
    fn resolve(&self, _: &SpawnSettings, _: &[(OsString, OsString)]) -> Result<Programs, String> {
        unreachable!("a refused start resolves no adapter")
    }
    fn start(
        &self,
        _: &SessionSpec,
        _: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        unreachable!("a refused start spawns no adapter")
    }
}

/// [`structured_fixture`] with the real check, and Claude's config file.
fn checked_fixture() -> (Fx, Arc<FakeState>, PathBuf) {
    let (fx, state) = structured_fixture();
    let dir = fx.home.join("claude-config");
    std::fs::create_dir_all(&dir).unwrap();
    fx.runner()
        .spawn_env
        .settings
        .write()
        .extra_env
        .push(EnvVar {
            key: "CLAUDE_CONFIG_DIR".to_owned(),
            value: dir.to_string_lossy().into_owned(),
        });
    fx.runner().set_folder_trust(Arc::new(session_folder_trust));
    fx.runner().set_structured_launcher(Arc::new(NeverLauncher));
    let config = dir.join(".claude.json");
    (fx, state, config)
}

/// Record the room's folder as trusted and let the fake adapter start.
fn trust(fx: &Fx, state: &Arc<FakeState>, config: &PathBuf) {
    let folder = fx.work.to_str().unwrap();
    let text = json!({ "projects": { folder: { "hasTrustDialogAccepted": true } } });
    std::fs::write(config, text.to_string()).unwrap();
    fx.runner()
        .set_structured_launcher(Arc::new(FakeLauncher(Arc::clone(state))));
}

/// The stream's one item is the failure the runner kept; returns its text.
fn refused_with(fx: &Fx, seen: &Seen, code: &str) -> String {
    let why = fx.runner().structured_start_error("h1").expect("refused");
    let item = HarnessUpdate::Unknown {
        tag: crate::structured::stream::START_FAILED_TAG.to_owned(),
        raw: json!({ "message": why, "code": code }),
    };
    assert_eq!(labels(seen), [format!("other {item:?}")]);
    assert_eq!(phase(fx), Some(ActivityPhase::Exited));
    assert!(fx.runner().structured_info("h1").is_none());
    why
}

#[test]
fn an_untrusted_folder_is_refused_before_anything_runs_and_not_retried() {
    let (fx, state, config) = checked_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    let why = refused_with(&fx, &seen, "folder_untrusted");
    assert_eq!(Some(why), FolderTrust::Untrusted.refusal().map(|r| r.1));
    assert_eq!(stored(&fx).session_id, None);

    // The attempt is recorded: a later pass neither retries nor repeats.
    fx.runner().reconcile_now();
    assert_eq!(labels(&seen).len(), 1);

    // The verdict is not cached: once trusted, the next start goes ahead.
    trust(&fx, &state, &config);
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(fx.runner().structured_start_error("h1"), None);
    assert_eq!(stored(&fx).session_id.as_deref(), Some("adapter-1"));
}

#[test]
fn an_unreadable_trust_record_is_refused_with_its_own_text() {
    let (fx, _state, config) = checked_fixture();
    std::fs::write(&config, "not json").unwrap();
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    let why = refused_with(&fx, &seen, "folder_trust_unreadable");
    assert!(why.contains("could not read"), "{why}");
    assert!(why.contains("not valid JSON"), "{why}");
    assert_eq!(stored(&fx).session_id, None);
}

#[test]
fn a_resume_in_an_untrusted_folder_is_refused_too() {
    let (fx, _state, _config) = checked_fixture();
    fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.session_id = Some("old".to_owned());
        })
        .unwrap();
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    refused_with(&fx, &seen, "folder_untrusted");
    assert_eq!(stored(&fx).session_id.as_deref(), Some("old"));
}

#[test]
fn a_trusted_folder_starts_as_before() {
    let (fx, state, config) = checked_fixture();
    trust(&fx, &state, &config);
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 1);
    assert!(fx.runner().structured_live("h1"));
}
