//! The seams of the structured runner (#937): what starts a session and
//! what a started one can do (so tests need no adapter), and where the
//! runner reports permission dialogs (the next step implements it).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use skein_proto::harness_update::ConfigOption;
use skein_proto::request::PromptImage;

use crate::acp::{AcpError, ElicitationOutcome, ElicitationRequest, PermissionOutcome};
use crate::spawn_settings::SpawnSettings;
use crate::structured::adapter::{check_version, locate_for_settings, resolve_claude};
use crate::structured::brings::Inspection;
use crate::structured::events::{PendingPermission, SessionEvents};
use crate::structured::probe;
use crate::structured::session::{SessionError, SessionSpec, StructuredSession};
use crate::structured::trust::FolderTrust;

/// Would Claude Code trust the folder (first argument) for a session spawned
/// with this environment (#1094)? Not part of [`StructuredLauncher`]: the
/// runner always holds the real check, and only a test can replace it.
pub(super) type TrustCheck =
    Arc<dyn Fn(&Path, &[(OsString, OsString)]) -> FolderTrust + Send + Sync>;

/// [`crate::structured::brings::inspect_folder`]: what a folder would bring,
/// from `cwd`, `repo_root` and `main_root` (#1120). Like [`TrustCheck`], only a
/// test can replace it.
pub(super) type FolderInspect =
    Arc<dyn Fn(&Path, Option<&Path>, Option<&Path>) -> Inspection + Send + Sync>;

/// The two programs a session needs, resolved.
#[derive(Debug, Clone)]
pub struct Programs {
    pub adapter: PathBuf,
    pub claude: PathBuf,
}

/// Starts structured sessions.
pub trait StructuredLauncher: Send + Sync {
    /// Find the adapter (and check its version) and `claude`. Blocking.
    ///
    /// # Errors
    /// A message safe to show the user (no paths, no environment values).
    fn resolve(
        &self,
        settings: &SpawnSettings,
        env: &[(OsString, OsString)],
    ) -> Result<Programs, String>;

    /// [`StructuredSession::start`]. Blocking (the handshake). The real
    /// launcher turns the liveness probe on.
    ///
    /// # Errors
    /// [`SessionError`], with a `user_message`.
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError>;
}

/// A started session, as the runner uses it: [`StructuredSession`]'s methods.
pub trait StructuredHandle: Send + Sync {
    fn session_id(&self) -> String;
    /// The config options the start reply listed; none by default.
    fn initial_config_options(&self) -> Vec<ConfigOption> {
        Vec::new()
    }
    fn is_live(&self) -> bool;
    /// # Errors
    /// The connection is gone.
    fn send_prompt(&self, text: &str, images: Vec<PromptImage>) -> Result<u64, AcpError>;
    /// # Errors
    /// The request is not pending, or the connection is closed.
    fn answer_permission(
        &self,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AcpError>;
    /// # Errors
    /// As [`answer_permission`](Self::answer_permission).
    fn answer_elicitation(
        &self,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AcpError>;
    /// # Errors
    /// The connection is gone.
    fn cancel_turn(&self) -> Result<(), AcpError>;
    /// `session/set_config_option`; the adapter's updated list when its
    /// reply has one. Blocks on the reply.
    ///
    /// # Errors
    /// The adapter's error reply ([`AcpError::Rpc`]) or a failed connection.
    fn set_config_option(
        &self,
        config_id: &str,
        value: &str,
    ) -> Result<Option<Vec<ConfigOption>>, AcpError>;
    /// Idempotent; may block for about two seconds.
    fn stop(&self);
}

impl StructuredHandle for StructuredSession {
    fn session_id(&self) -> String {
        StructuredSession::session_id(self).to_owned()
    }

    fn initial_config_options(&self) -> Vec<ConfigOption> {
        StructuredSession::initial_config_options(self).to_vec()
    }

    fn is_live(&self) -> bool {
        StructuredSession::is_live(self)
    }

    fn send_prompt(&self, text: &str, images: Vec<PromptImage>) -> Result<u64, AcpError> {
        StructuredSession::send_prompt(self, text, images)
    }

    fn answer_permission(
        &self,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AcpError> {
        StructuredSession::answer_permission(self, request_id, outcome)
    }

    fn answer_elicitation(
        &self,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AcpError> {
        StructuredSession::answer_elicitation(self, request_id, outcome)
    }

    fn cancel_turn(&self) -> Result<(), AcpError> {
        StructuredSession::cancel_turn(self)
    }

    fn set_config_option(
        &self,
        config_id: &str,
        value: &str,
    ) -> Result<Option<Vec<ConfigOption>>, AcpError> {
        StructuredSession::set_config_option(self, config_id, value)
    }

    fn stop(&self) {
        StructuredSession::stop(self);
    }
}

/// The real launcher: the installed adapter over [`StructuredSession`].
pub struct RealLauncher;

impl StructuredLauncher for RealLauncher {
    fn resolve(
        &self,
        settings: &SpawnSettings,
        env: &[(OsString, OsString)],
    ) -> Result<Programs, String> {
        let began = std::time::Instant::now();
        let adapter = locate_for_settings(settings).map_err(|e| e.user_message())?;
        let locate_ms = began.elapsed().as_millis();
        let version_began = std::time::Instant::now();
        let version = check_version(&adapter, env).map_err(|e| e.user_message());
        let check_version_ms = version_began.elapsed().as_millis();
        if let Err(message) = version {
            tracing::info!(
                locate_ms,
                check_version_ms,
                "structured: resolve failed at the version check"
            );
            return Err(message);
        }
        let claude_began = std::time::Instant::now();
        let claude = resolve_claude(settings);
        tracing::info!(
            locate_ms,
            check_version_ms,
            resolve_claude_ms = claude_began.elapsed().as_millis(),
            "structured: adapter and claude resolved"
        );
        let claude = claude.ok_or_else(|| {
            "claude was not found. Structured mode needs Claude Code installed.".to_owned()
        })?;
        Ok(Programs { adapter, claude })
    }

    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        StructuredSession::start(spec, events, Some(probe::INTERVAL))
            .map(|s| Box::new(s) as Box<dyn StructuredHandle>)
    }
}

/// Where the runner reports a structured session's permission dialogs. The
/// calls come from the session's reader thread: they must not block.
pub trait StructuredPermissionSink: Send + Sync {
    /// `true`: the sink took the request, and a dialog is (or stays) pending.
    /// `false`: nothing can ever answer it, so the caller must.
    fn requested(&self, harness_id: &str, permission: PendingPermission) -> bool;
    fn cancelled(&self, harness_id: &str, request_id: &Value);
    /// The session is gone (ended or stopped): every dialog it had is void.
    fn session_ended(&self, harness_id: &str);
}

/// Where the runner reports a structured session's questions (#1169), from
/// the same threads and under the same rules as [`StructuredPermissionSink`].
pub trait StructuredQuestionSink: Send + Sync {
    /// `true`: the sink took the form, and a question is (or stays) open.
    /// `false`: nothing will ever answer it, so the caller must.
    fn requested(&self, harness_id: &str, room_id: &str, request: &ElicitationRequest) -> bool;
    fn cancelled(&self, harness_id: &str, request_id: &Value);
    /// The running turn was cancelled: every open question of it is void, and
    /// the agent still waits for its reply.
    fn turn_cancelled(&self, harness_id: &str);
    /// The session is gone (ended or stopped): every question it had is void.
    fn session_ended(&self, harness_id: &str);
}

/// The question sink until [`Daemon::build`](crate::daemon::Daemon) binds one.
pub struct NoQuestionSink;

impl StructuredQuestionSink for NoQuestionSink {
    fn requested(&self, _: &str, _: &str, _: &ElicitationRequest) -> bool {
        false
    }
    fn cancelled(&self, _: &str, _: &Value) {}
    fn turn_cancelled(&self, _: &str) {}
    fn session_ended(&self, _: &str) {}
}

/// The sink until the next step binds a real one.
pub struct NoPermissionSink;

impl StructuredPermissionSink for NoPermissionSink {
    fn requested(&self, _: &str, _: PendingPermission) -> bool {
        false
    }
    fn cancelled(&self, _: &str, _: &Value) {}
    fn session_ended(&self, _: &str) {}
}
