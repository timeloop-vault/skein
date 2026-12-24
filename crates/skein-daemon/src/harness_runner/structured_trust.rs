//! The folder-trust question of a structured harness (#1120): what a client is
//! shown, the yes it sends back, and Skein's own record of it. Skein never
//! writes Claude Code's files; a start is allowed when either record covers
//! the folder. Item texts and folder contents are never logged.

use std::path::Path;

use ring::digest::{SHA256, digest};
use skein_proto::folder_trust::{FolderTrustReport, FolderTrustState};
use skein_proto::harness_started::StartInitiator;
use skein_proto::rooms::{Harness, Room};

use super::{EnsureError, EnsureRequest, HarnessRunner, Refusal};
use crate::db::FolderTrustRow;
use crate::pty::command::harness_identity;
use crate::pty::{StructuredEnv, structured_claude_env};
use crate::room_paths::strip_verbatim;
use crate::spawn_settings::SpawnSettings;
use crate::structured::adapter::ADAPTER_COMMAND;
use crate::structured::brings::plain_chars;
use crate::structured::trust::{
    FolderTrust, candidate_keys, key_of, too_wide_to_trust, trust_roots,
};

/// Why the question could not be read or answered. Displays as
/// `<code>: <sentence>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrustError {
    UnknownHarness,
    NotStructured,
    FolderMissing,
    /// The token does not match what the folder brings now.
    Changed,
    /// A record for the folder would cover far too much.
    NotStorable,
    /// The database's own message.
    StoreFailed(String),
    /// The yes was stored, but the session did not start.
    StartFailed(String),
}

impl std::fmt::Display for TrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownHarness => f.write_str("unknown_harness: no such harness"),
            Self::NotStructured => {
                f.write_str("not_structured: this harness does not run in structured mode")
            }
            Self::FolderMissing => f.write_str("folder_missing: the harness's folder is missing"),
            Self::Changed => f.write_str(
                "changed: the folder's settings changed since the question was shown; read it again",
            ),
            Self::NotStorable => f.write_str(
                "not_storable: trusting the home directory, a folder above it or a filesystem root \
                 would cover every folder under it",
            ),
            Self::StoreFailed(e) => write!(f, "store_failed: {e}"),
            Self::StartFailed(e) => write!(f, "start_failed: {e}"),
        }
    }
}

impl std::error::Error for TrustError {}

/// The folder a structured session of `harness` runs in; `None` when it has
/// none or it is gone. The remote scope claims this same folder.
pub(crate) fn structured_cwd(room: &Room, harness: &Harness) -> Option<String> {
    harness
        .cwd
        .clone()
        .or_else(|| room.cwd.clone())
        .filter(|c| {
            crate::room_gate::folder_state(Path::new(c)) != crate::room_gate::FolderState::Missing
        })
}

/// What the trust card shows, and what an accept needs besides.
struct Assessment {
    report: FolderTrustReport,
    room_id: String,
    /// The folder a yes would trust, resolved.
    target: std::path::PathBuf,
    /// [`Self::target`] as stored; the report's is cleaned for display.
    folder: String,
    /// A record for [`Self::target`] would cover far too much.
    too_wide: bool,
}

impl HarnessRunner {
    /// The environment a structured session of `harness` is spawned with.
    pub(super) fn structured_spawn_env(
        &self,
        settings: &SpawnSettings,
        room_id: &str,
        harness: &Harness,
        request_profile: Option<&str>,
    ) -> StructuredEnv {
        let identity = harness_identity(&self.endpoint, &self.db, room_id, &harness.id);
        structured_claude_env(
            ADAPTER_COMMAND,
            settings,
            identity.as_ref(),
            Some(&self.harness_config),
            request_profile.or(harness.env_profile.as_deref()),
        )
    }

    /// Whether Skein's own record covers `cwd`.
    fn skein_trusts(&self, cwd: &Path) -> Result<bool, String> {
        self.db.folder_trust_any(&candidate_keys(cwd))
    }

    /// [`skein_trusts`](Self::skein_trusts) for a start: a record that cannot
    /// be read does not count.
    pub(super) fn skein_trusts_or_false(&self, cwd: &Path) -> bool {
        self.skein_trusts(cwd).unwrap_or_else(|error| {
            tracing::warn!(%error, "structured: Skein's folder trust record could not be read");
            false
        })
    }

    /// Whether the harness's folder is trusted and, when it is not, what it
    /// would bring. Blocking: it reads the folder.
    ///
    /// # Errors
    /// [`TrustError`].
    pub(crate) fn structured_folder_trust(
        &self,
        harness_id: &str,
    ) -> Result<FolderTrustReport, TrustError> {
        self.assess_folder(harness_id).map(|a| a.report)
    }

    /// Record the user's yes and start the harness. `token` is the report's;
    /// `origin` (`local` or `remote`) is stored as given. A folder that is
    /// already trusted stores nothing. Blocking.
    ///
    /// # Errors
    /// [`TrustError`]; after `StartFailed` the yes stays stored.
    pub(crate) fn structured_folder_trust_accept(
        &self,
        harness_id: &str,
        token: &str,
        origin: &str,
    ) -> Result<(), TrustError> {
        let found = self.assess_folder(harness_id)?;
        if found.report.state != FolderTrustState::Trusted {
            if token != found.report.token {
                return Err(TrustError::Changed);
            }
            if found.too_wide {
                return Err(TrustError::NotStorable);
            }
            self.db
                .folder_trust_insert(&FolderTrustRow {
                    folder_key: key_of(&found.target),
                    folder: found.folder,
                    trusted_at_ms: crate::review::now_ms(),
                    origin: origin.to_owned(),
                })
                .map_err(TrustError::StoreFailed)?;
            tracing::info!(harness = %harness_id, origin, "structured: folder trusted in Skein");
        }
        let request = EnsureRequest {
            room_id: found.room_id,
            harness_id: harness_id.to_owned(),
            rows: 0,
            cols: 0,
            env_profile: None,
            restart: false,
            expect_cmd: None,
            expect_launch: None,
            initiator: StartInitiator::View,
        };
        match self.ensure_running(&request, None) {
            // A structured start that worked answers with this refusal.
            Ok(_) | Err(EnsureError::Refused(Refusal::Structured)) => Ok(()),
            Err(EnsureError::Refused(r)) => Err(TrustError::StartFailed(r.code().to_owned())),
            Err(EnsureError::SpawnFailed(message)) => Err(TrustError::StartFailed(message)),
        }
    }

    fn assess_folder(&self, harness_id: &str) -> Result<Assessment, TrustError> {
        let (room_id, harness) = self
            .store
            .find_harness(harness_id)
            .ok_or(TrustError::UnknownHarness)?;
        if !harness.is_structured() {
            return Err(TrustError::NotStructured);
        }
        let rooms = self.store.rooms();
        let room = rooms
            .iter()
            .find(|r| r.id == room_id)
            .ok_or(TrustError::UnknownHarness)?;
        let cwd = structured_cwd(room, &harness).ok_or(TrustError::FolderMissing)?;
        let cwd = Path::new(&cwd);
        let settings = self.spawn_env.snapshot();
        let env = self
            .structured_spawn_env(&settings, &room_id, &harness, None)
            .env;
        let trust = std::sync::Arc::clone(&self.structured.trust.lock());
        let claude = trust(cwd, &env);

        let trusted_by = if claude == FolderTrust::Trusted {
            Some("claude")
        } else if self.skein_trusts(cwd).map_err(TrustError::StoreFailed)? {
            Some("skein")
        } else {
            None
        };
        let (state, reason) = match claude {
            _ if trusted_by.is_some() => (FolderTrustState::Trusted, None),
            FolderTrust::Unreadable(reason) => (FolderTrustState::Unreadable, Some(reason)),
            _ => (FolderTrustState::Untrusted, None),
        };

        let found = trust_roots(cwd);
        let target = found.target().to_path_buf();
        let folder = strip_verbatim(&target.to_string_lossy()).replace('\\', "/");
        let mut report = FolderTrustReport {
            state,
            trusted_by: trusted_by.map(str::to_owned),
            // Never cut: the leaf name is what tells folders apart.
            folder: plain_chars(&folder).collect(),
            covers_worktrees: found.repo_root.is_some() || found.main_root.is_some(),
            reason,
            brings: Vec::new(),
            uninspected: Vec::new(),
            token: String::new(),
        };
        if trusted_by.is_none() {
            let inspect = std::sync::Arc::clone(&self.structured.inspect.lock());
            let inspection = inspect(cwd, found.repo_root.as_deref(), found.main_root.as_deref());
            report.token = token_of(&inspection.digest, &key_of(&target));
            report.brings = inspection.groups;
            report.uninspected = inspection.uninspected;
        }
        Ok(Assessment {
            report,
            room_id,
            too_wide: too_wide_to_trust(&target, &env, skein_harness::home_dir().as_deref()),
            target,
            folder,
        })
    }
}

/// Names what was shown: the inspected files and the folder a yes would trust.
fn token_of(inspected: &[u8; 32], target_key: &str) -> String {
    use std::fmt::Write as _;
    let mut input = inspected.to_vec();
    input.extend_from_slice(target_key.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest(&SHA256, &input).as_ref() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
