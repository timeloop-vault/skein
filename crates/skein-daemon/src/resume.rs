//! Chapter 5 — transparent harness resume: the Tauri-free probe logic.
//!
//! Probes the underlying tools' on-disk session storage so Skein can
//! capture and validate session ids. The storage layouts and queries
//! themselves live in `skein-harness` (#209); the app's `resume.rs` is
//! the command boundary around this module, collapsing errors to
//! `String` and treating "no home dir" / "no db" as empty.

use std::path::PathBuf;

use skein_harness::opencode::presence::{SessionPresence, session_presence};
use skein_harness::{claude, hermes, opencode};

/// Path to opencode's on-disk session db. Returns `None` when the home
/// dir can't be resolved — exotic environments (some CI / sandboxes) —
/// in which case the caller treats it the same as "db doesn't exist."
pub fn opencode_db_path() -> Option<PathBuf> {
    skein_harness::home_dir().map(|home| opencode::db_path(&home))
}

/// Open opencode's db read-only, or `None` when it isn't there (the
/// user has never run opencode) or `HOME` isn't set.
fn open_opencode_db() -> Result<Option<rusqlite::Connection>, String> {
    let Some(db_path) = opencode_db_path() else {
        return Ok(None);
    };
    if !db_path.exists() {
        return Ok(None);
    }
    opencode::open_read_only(&db_path)
        .map(Some)
        .map_err(|e| format!("open opencode.db: {e}"))
}

/// IDs of all non-archived opencode sessions whose `directory` matches
/// `cwd`, newest first. Empty vec when the db doesn't exist or `HOME`
/// isn't set.
///
/// Async: opens the sqlite db and runs a query against it — real disk
/// I/O, and #171 wants that off the main thread.
pub async fn opencode_list_sessions(cwd: String) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        let Some(conn) = open_opencode_db()? else {
            return Ok(Vec::new());
        };
        opencode::session_ids_for_directory(&conn, &cwd).map_err(|e| format!("query: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Which opencode session tables (v1 `session`, v2 `session_v2`) hold a
/// non-archived row for `id` (#679). No home or no db reads as absent from
/// both. Blocking: opens and queries opencode.db.
///
/// # Errors
/// The db could not be opened or queried.
pub fn opencode_session_presence_blocking(id: &str) -> Result<SessionPresence, String> {
    let Some(conn) = open_opencode_db()? else {
        return Ok(SessionPresence::default());
    };
    session_presence(&conn, id).map_err(|e| format!("exists: {e}"))
}

/// Async wrapper over [`opencode_session_presence_blocking`] (#171).
///
/// # Errors
/// As the blocking form, or the blocking task failed.
pub async fn opencode_session_presence(id: String) -> Result<SessionPresence, String> {
    tokio::task::spawn_blocking(move || opencode_session_presence_blocking(&id))
        .await
        .map_err(|e| e.to_string())?
}

/// Phase 4: does the opencode session row for `id` still exist (and
/// is non-archived)? `v2` says the harness last ran opencode v2: then either
/// table counts, because that version is only the last spawn's and a v1-only
/// id must reach the spawn, which explains it (#679). Without it, only the
/// v1 table counts, as before v2.
///
/// Async: same opencode.db read as `opencode_list_sessions` (#171).
pub async fn opencode_session_exists(id: String, v2: bool) -> Result<bool, String> {
    let presence = opencode_session_presence(id).await?;
    Ok(if v2 { presence.any() } else { presence.v1 })
}

/// Phase 4: does Claude still have a session file for this id? Scans
/// every project dir rather than recomputing the lossy cwd encoding —
/// see `skein_harness::claude::session_exists`.
///
/// Async: a directory scan across every Claude project dir — real
/// disk I/O run at boot for every restored harness at once (#171).
pub async fn claude_session_exists(id: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        skein_harness::home_dir().is_some_and(|home| claude::session_exists(&home, &id))
    })
    .await
    .map_err(|e| e.to_string())
}

/// #624: does Hermes' `state.db` still hold a live session `id`? A
/// missing home or db file is `true` ("can't tell"): `HERMES_HOME` may
/// differ between Skein's environment and Hermes's own, and a `false`
/// makes hydrate strip the stored id for good. Only an existing db
/// without the row (or with it archived) is `false`.
///
/// `resolve_db` finds the db path and runs inside the blocking task.
///
/// Async: opens and queries sqlite, so off the main thread (#171).
pub async fn hermes_session_exists(
    resolve_db: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    id: String,
) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        let Some(db) = resolve_db() else {
            return Ok(true);
        };
        hermes_exists_in(&db, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The `state.db` of the harness's own Hermes profile (`None`: the
/// default). `None` back when there is no Hermes home or the profile
/// name is invalid, which callers read as "can't tell".
pub fn profile_db(
    settings: &crate::spawn_settings::SpawnSettings,
    profile: Option<&str>,
) -> Option<PathBuf> {
    profile_db_in(
        crate::hermes_profile::effective_root(settings)?.as_path(),
        profile,
    )
}

pub fn profile_db_in(root: &std::path::Path, profile: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = profile
        && !hermes::valid_profile_name(p)
    {
        tracing::warn!(profile = p, "invalid Hermes profile name; not probing");
        return None;
    }
    Some(hermes::state_db_path(&hermes::profile_home(root, profile)))
}

/// `hermes_session_exists` against the db at `db`; a missing file is
/// `true` (can't tell), see the command.
fn hermes_exists_in(db: &std::path::Path, id: &str) -> Result<bool, String> {
    if !db.exists() {
        return Ok(true);
    }
    hermes::session_exists(db, id).map_err(|e| format!("hermes exists: {e}"))
}

pub use skein_proto::resume::{PendingDto, TranscriptStatDto};

/// The claim for `harness_id` against the db at `db`: sessions in `cwd`
/// started since the earliest pending spawn (less clock skew), assigned
/// by `assign_sessions`. `None` when nothing is assigned to it.
fn claim_session_in(
    db: &std::path::Path,
    cwd: &str,
    harness_id: &str,
    pending: &[PendingDto],
    claimed: &[String],
    local_minus_utc_minutes: i32,
) -> Result<Option<String>, String> {
    let Some(earliest) = pending.iter().map(|p| p.spawned_at_ms).min() else {
        return Ok(None);
    };
    #[allow(clippy::cast_precision_loss)]
    let since = (earliest - hermes::CLOCK_SKEW_MS) as f64 / 1000.0;
    // The row stores `os.getcwd()`, which may be the canonical spelling
    // of what Skein holds; query both forms and merge by id.
    let mut candidates: Vec<hermes::SessionCandidate> = Vec::new();
    let mut forms = vec![cwd.to_string()];
    if let Ok(canon) = dunce::canonicalize(cwd) {
        let canon = canon.to_string_lossy().into_owned();
        if canon != cwd {
            forms.push(canon);
        }
    }
    for form in &forms {
        let found = hermes::tui_sessions_in_cwd(db, form, since)
            .map_err(|e| format!("hermes claim: {e}"))?;
        for c in found {
            if !candidates.iter().any(|x| x.id == c.id) {
                candidates.push(c);
            }
        }
    }
    candidates.sort_by(|a, b| {
        a.started_at
            .total_cmp(&b.started_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    let pending: Vec<hermes::PendingHarness> = pending
        .iter()
        .map(|p| hermes::PendingHarness {
            harness_id: p.harness_id.clone(),
            spawned_at_ms: p.spawned_at_ms,
        })
        .collect();
    let claimed: std::collections::HashSet<String> = claimed.iter().cloned().collect();
    let mut assigned =
        hermes::assign_sessions(&candidates, &pending, &claimed, local_minus_utc_minutes);
    Ok(assigned.remove(harness_id))
}

/// #624: which Hermes session (if any) belongs to `harness_id`? See
/// `skein_harness::hermes::assign_sessions` for the rule.
///
/// `resolve_db` finds the db path and runs inside the blocking task.
///
/// Async: sqlite read, off the main thread (#171).
pub async fn hermes_claim_session(
    resolve_db: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    cwd: String,
    harness_id: String,
    pending: Vec<PendingDto>,
    claimed: Vec<String>,
    local_minus_utc_minutes: i32,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || {
        let Some(db) = resolve_db() else {
            return Ok(None);
        };
        let found = claim_session_in(
            &db,
            &cwd,
            &harness_id,
            &pending,
            &claimed,
            local_minus_utc_minutes,
        )?;
        if let Some(session_id) = &found {
            tracing::info!(%harness_id, %session_id, "hermes session claimed");
        }
        Ok(found)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stat `path`; `None` when it doesn't exist.
fn stat_transcript(path: &std::path::Path) -> Result<Option<TranscriptStatDto>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("stat transcript: {e}")),
    };
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    Ok(Some(TranscriptStatDto {
        size: meta.len(),
        mtime_ms,
    }))
}

/// Stat the main transcript for `session_id` at the COMPUTED path only.
/// The tail also falls back to a directory scan when that path misses,
/// so `tail_silent_file_growing` is blind when the cwd encoding drifts
/// (#259). `None` when the file doesn't exist. One stat, so it
/// runs inline rather than on the blocking pool.
pub fn claude_transcript_stat(
    session_id: &str,
    cwd: &str,
) -> Result<Option<TranscriptStatDto>, String> {
    if session_id.is_empty() || session_id.contains(['/', '\\']) {
        return Err("invalid session id".to_string());
    }
    let Some(home) = skein_harness::home_dir() else {
        return Ok(None);
    };
    stat_transcript(&claude::session_jsonl_path(&home, cwd, session_id))
}

/// Does any project directory hold `<session_id>.jsonl` (#1080)? A scan, not
/// the computed path, so a drifted cwd encoding (#259) still finds it.
/// `None` = cannot tell.
#[must_use]
pub fn claude_transcript_anywhere(session_id: &str) -> Option<bool> {
    let home = crate::spawn_env::state::home_dir()?;
    claude_transcript_anywhere_in(&home, session_id)
}

fn claude_transcript_anywhere_in(home: &std::path::Path, session_id: &str) -> Option<bool> {
    if session_id.is_empty() || session_id.contains(['/', '\\']) {
        return None;
    }
    claude::check_session(home, session_id).ok()
}

/// [`claude_session_exists`] for [`probe_session`], which must tell "no such
/// session" from "cannot tell".
async fn claude_session_check(id: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || {
        claude_session_check_in(skein_harness::home_dir().as_deref(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The error holds no path.
fn claude_session_check_in(home: Option<&std::path::Path>, id: &str) -> Result<bool, String> {
    let home = home.ok_or("no home directory")?;
    claude::check_session(home, id)
        .map_err(|e| format!("Claude projects folder unreadable: {}", e.kind()))
}

/// The real "does this harness's session still exist" probe, used by the
/// runner's spawn-time derivation (#752). Runs on a blocking thread, so the
/// async probes are driven with the ambient runtime handle; with none, the
/// probe errors (the spawn treats that as unknown, #846).
/// Hermes without a `spawn_env` reads as "can't tell" (`Ok(true)`).
///
/// # Errors
/// No ambient runtime, or the underlying probe failed.
pub fn probe_session(
    spawn_env: Option<&crate::spawn_env::state::SpawnEnvState>,
    h: &skein_proto::rooms::Harness,
) -> Result<bool, String> {
    use skein_proto::harness_kind::HarnessKind;

    let sid = h.session_id.clone().unwrap_or_default();
    let handle = tokio::runtime::Handle::try_current().map_err(|e| e.to_string())?;
    match HarnessKind::from_name(&h.kind) {
        Some(HarnessKind::Claude) => handle.block_on(claude_session_check(sid)),
        // Either table: the stored `opencode_version` is only the last spawn's
        // result, so the version-exact check is the spawn's (#679).
        Some(HarnessKind::Opencode) => handle
            .block_on(opencode_session_presence(sid))
            .map(SessionPresence::any),
        Some(HarnessKind::Hermes) => {
            let Some(env) = spawn_env else {
                return Ok(true);
            };
            let settings = env.snapshot();
            let profile = h.hermes_profile.clone();
            let resolve = move || -> Option<PathBuf> { profile_db(&settings, profile.as_deref()) };
            handle.block_on(hermes_session_exists(resolve, sid))
        }
        _ => Ok(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_transcript_reports_size_and_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        std::fs::write(&path, b"hello").unwrap();
        let stat = stat_transcript(&path).unwrap().unwrap();
        assert_eq!(stat.size, 5);
        assert!(stat.mtime_ms > 0);
    }

    fn hermes_db(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("state.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE sessions (id TEXT PRIMARY KEY, \
             source TEXT, parent_session_id TEXT, started_at REAL, cwd TEXT, \
             archived INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        // 2026-01-01 12:00:00 UTC, matching the id's stamp at offset 0.
        conn.execute(
            "INSERT INTO sessions (id, source, parent_session_id, started_at, cwd, archived) \
             VALUES ('20260101_120000_abcdef', 'tui', NULL, 1767268800.5, '/work/a', 0)",
            [],
        )
        .unwrap();
        path
    }

    #[test]
    fn hermes_claim_returns_this_harnesses_session() {
        let dir = tempfile::tempdir().unwrap();
        let db = hermes_db(dir.path());
        let pending = [PendingDto {
            harness_id: "h1".into(),
            spawned_at_ms: 1_767_268_798_000,
        }];
        let got = claim_session_in(&db, "/work/a", "h1", &pending, &[], 0).unwrap();
        assert_eq!(got.as_deref(), Some("20260101_120000_abcdef"));
        let claimed = ["20260101_120000_abcdef".to_string()];
        assert_eq!(
            claim_session_in(&db, "/work/a", "h1", &pending, &claimed, 0).unwrap(),
            None
        );
    }

    #[test]
    fn hermes_claim_matches_the_canonical_spelling_of_cwd() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("w")).unwrap();
        let canon = dunce::canonicalize(dir.path().join("w")).unwrap();
        let db = dir.path().join("state.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT,              parent_session_id TEXT, started_at REAL, cwd TEXT,              archived INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, source, parent_session_id, started_at, cwd, archived)              VALUES ('20260101_120000_abcdef', 'tui', NULL, 1767268800.5, ?1, 0)",
            [canon.to_string_lossy().as_ref()],
        )
        .unwrap();
        drop(conn);
        // A non-canonical spelling: a `.` segment.
        let spelled = canon.join(".").to_string_lossy().into_owned();
        let pending = [PendingDto {
            harness_id: "h1".into(),
            spawned_at_ms: 1_767_268_798_000,
        }];
        let got = claim_session_in(&db, &spelled, "h1", &pending, &[], 0).unwrap();
        assert_eq!(got.as_deref(), Some("20260101_120000_abcdef"));
    }

    #[test]
    fn hermes_exists_missing_db_is_unknown_but_missing_row_is_false() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(hermes_exists_in(&dir.path().join("none.db"), "x"), Ok(true));
        let db = hermes_db(dir.path());
        assert_eq!(hermes_exists_in(&db, "20260101_120000_abcdef"), Ok(true));
        assert_eq!(hermes_exists_in(&db, "nope"), Ok(false));
    }

    #[test]
    fn hermes_claim_on_missing_db_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let pending = [PendingDto {
            harness_id: "h1".into(),
            spawned_at_ms: 1_767_268_798_000,
        }];
        let got = claim_session_in(
            &dir.path().join("none.db"),
            "/work/a",
            "h1",
            &pending,
            &[],
            0,
        );
        assert_eq!(got, Ok(None));
    }

    #[test]
    fn hermes_probe_and_claim_read_the_profiles_own_db() {
        let root = tempfile::tempdir().unwrap();
        let pdir = root.path().join("profiles").join("work");
        std::fs::create_dir_all(&pdir).unwrap();
        hermes_db(&pdir);
        // Default db does not exist; the work profile's does.
        let work = profile_db_in(root.path(), Some("Work")).unwrap();
        assert_eq!(work, pdir.join("state.db"));
        assert_eq!(hermes_exists_in(&work, "20260101_120000_abcdef"), Ok(true));
        assert_eq!(hermes_exists_in(&work, "nope"), Ok(false));
        let default = profile_db_in(root.path(), None).unwrap();
        assert_eq!(default, root.path().join("state.db"));
        assert_eq!(
            profile_db_in(root.path(), Some("default")).unwrap(),
            default
        );
        let pending = [PendingDto {
            harness_id: "h1".into(),
            spawned_at_ms: 1_767_268_798_000,
        }];
        let got = claim_session_in(&work, "/work/a", "h1", &pending, &[], 0).unwrap();
        assert_eq!(got.as_deref(), Some("20260101_120000_abcdef"));
        assert_eq!(
            claim_session_in(&default, "/work/a", "h1", &pending, &[], 0),
            Ok(None)
        );
    }

    #[test]
    fn invalid_hermes_profile_name_means_no_db() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(profile_db_in(root.path(), Some("../x")), None);
        assert_eq!(profile_db_in(root.path(), Some("sudo")), None);
    }

    #[test]
    fn stat_transcript_missing_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(stat_transcript(&dir.path().join("nope.jsonl")), Ok(None));
    }

    #[test]
    fn transcript_anywhere_scans_every_project_dir() {
        let home = tempfile::tempdir().unwrap();
        // No projects dir at all: definitely no transcript.
        assert_eq!(
            claude_transcript_anywhere_in(home.path(), "sid"),
            Some(false)
        );
        let other = claude::projects_dir(home.path()).join("some-other-encoding");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(
            claude_transcript_anywhere_in(home.path(), "sid"),
            Some(false)
        );
        std::fs::write(other.join("sid.jsonl"), "{}").unwrap();
        assert_eq!(
            claude_transcript_anywhere_in(home.path(), "sid"),
            Some(true)
        );
        assert_eq!(claude_transcript_anywhere_in(home.path(), ""), None);
        assert_eq!(claude_transcript_anywhere_in(home.path(), "a/b"), None);
        // A project dir that cannot be asked (a NUL fails the stat everywhere).
        assert_eq!(claude_transcript_anywhere_in(home.path(), "a\0b"), None);
    }

    #[test]
    fn transcript_anywhere_cannot_tell_when_the_projects_root_is_unreadable() {
        let home = tempfile::tempdir().unwrap();
        let root = claude::projects_dir(home.path());
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        std::fs::write(&root, "not a directory").unwrap();
        assert_eq!(claude_transcript_anywhere_in(home.path(), "sid"), None);
    }

    #[test]
    fn claude_session_check_tells_missing_from_cannot_tell() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(claude_session_check_in(Some(home.path()), "sid"), Ok(false));
        assert!(claude_session_check_in(None, "sid").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn claude_session_check_of_an_unreadable_projects_dir_errs_without_a_path() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let root = claude::projects_dir(home.path());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o000)).unwrap();
        let got = claude_session_check_in(Some(home.path()), "sid");
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        let error = got.unwrap_err();
        assert!(!error.contains(['/', '\\']), "{error}");
    }

    /// The home comes from the environment, so the test runs itself again in a
    /// child process with its own.
    #[test]
    fn probe_session_cannot_tell_for_a_claude_projects_dir_it_cannot_read() {
        const CHILD: &str = "SKEIN_TEST_PROBE_CHILD";
        const NAME: &str =
            "resume::tests::probe_session_cannot_tell_for_a_claude_projects_dir_it_cannot_read";
        if std::env::var_os(CHILD).is_some() {
            let harness = serde_json::from_value(serde_json::json!({
                "id": "h1", "kind": "claude", "name": "h1", "status": "idle",
                "model": "", "tokens": "0", "sessionId": "sid",
            }))
            .unwrap();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let _entered = runtime.enter();
            let got = probe_session(None, &harness);
            assert!(got.is_err(), "{got:?}");
            return;
        }
        // A plain file where the projects dir belongs.
        let home = tempfile::tempdir().unwrap();
        let root = claude::projects_dir(home.path());
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        std::fs::write(&root, "not a directory").unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME])
            .env(CHILD, "1")
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{out}");
        assert!(out.contains("1 passed"), "{out}");
    }
}
