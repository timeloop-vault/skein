//! One structured Claude session from start to stop (#937): the adapter
//! process, the ACP handshake, the session and its mode, then prompts,
//! permission answers and cancel until `stop`.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use skein_proto::harness_update::ConfigOption;
use skein_proto::request::PromptImage;

use crate::acp::{
    AcpError, Connection, ElicitationOutcome, ExistingSession, NewSession, PermissionOutcome,
    initialize, load_session, new_session, set_mode,
};
use crate::spawn_settings::ChildPriority;

use super::adapter::AdapterError;
use super::config_options::parse_config_options;
use super::events::{Core, EndReason, Handler, SessionEvents};
use super::probe::{Probe, ProbeSpec};
use super::process::AdapterProcess;

/// The permission mode every structured session runs in, set explicitly
/// after the session exists. Left alone, a new session would default to
/// `auto`, which asks nothing, and a resumed one would restore whatever
/// mode its transcript last had; both would silently skip the permission
/// dialogs Skein shows. `default` asks for everything not already allowed.
pub const PERMISSION_MODE: &str = "default";

/// How long `stop` gives the adapter to exit once its stdin is closed.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// The same, when cleaning up after a failed start.
const ABORT_WAIT: Duration = Duration::from_millis(500);

/// The MCP servers handed to `session/new` and `session/load`: none.
/// Skein's own MCP server reaches Claude Code through the plugin's
/// `.mcp.json`, exactly as in PTY mode (the plugin dir goes in the session
/// options, see [`claude_options`]). This is the one place to change if the
/// server should be passed over ACP instead.
#[must_use]
pub fn mcp_servers() -> Value {
    json!([])
}

/// Everything about one harness a structured session needs, as plain data.
#[derive(Debug, Clone)]
pub struct SessionSpec {
    pub harness_id: String,
    pub room_id: String,
    pub cwd: PathBuf,
    /// An existing Claude session id whose transcript the caller found.
    pub resume: Option<String>,
    /// The cleaned harness environment (`pty::structured_claude_env`).
    pub env: Vec<(OsString, OsString)>,
    /// `Some` only when Claude plugin injection is on.
    pub plugin_dir: Option<PathBuf>,
    /// The record's `Harness.agent` (the PTY's `--agent`); blank is none.
    pub agent: Option<String>,
    pub adapter_program: PathBuf,
    pub claude_program: PathBuf,
    pub priority: ChildPriority,
}

/// Why a session did not start. Carries no message bodies, paths or
/// environment values: [`SessionError::user_message`] is safe to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    Adapter(AdapterError),
    /// An ACP step failed: the step and the error.
    Acp(&'static str, AcpError),
    /// The adapter reported a different agent than the requested one as
    /// active: it silently starts the default agent for a name it does not
    /// know.
    AgentNotAccepted {
        requested: String,
    },
    /// The reply has no `agent` entry at all, so the requested agent cannot be
    /// confirmed (the start fails closed).
    AgentNotReported {
        requested: String,
    },
}

impl SessionError {
    /// A short message for the user.
    #[must_use]
    pub fn user_message(&self) -> String {
        match self {
            Self::Adapter(e) => e.user_message(),
            Self::Acp(step, e) => {
                let why = match e {
                    AcpError::Closed => "the adapter exited".to_owned(),
                    AcpError::Timeout => "it did not answer in time".to_owned(),
                    AcpError::Rpc { code, .. } => format!("it refused (error {code})"),
                    AcpError::Protocol(_) | AcpError::NotPending => {
                        "it sent something unexpected".to_owned()
                    }
                    AcpError::Io(_) => "its pipe failed".to_owned(),
                };
                format!("Structured mode could not {step}: {why}.")
            }
            Self::AgentNotAccepted { requested } => format!(
                "The session was not started: agent \"{requested}\" was not accepted in structured mode."
            ),
            Self::AgentNotReported { requested } => format!(
                "The session was not started: the adapter did not report which agent is active, so agent \"{requested}\" could not be confirmed."
            ),
        }
    }
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Adapter(e) => e.fmt(f),
            Self::Acp(step, e) => write!(f, "{step}: {e}"),
            Self::AgentNotAccepted { requested } => {
                write!(f, "agent {requested:?} not accepted by the adapter")
            }
            Self::AgentNotReported { requested } => {
                write!(f, "adapter did not report the active agent ({requested:?})")
            }
        }
    }
}

impl std::error::Error for SessionError {}

/// `_meta.claudeCode.options` for the session: Skein's plugin when injected
/// and the requested agent; `None` when neither applies. A blank agent name
/// counts as none, like `--agent` in the PTY argv.
fn claude_options(plugin_dir: Option<&Path>, agent: Option<&str>) -> Option<Value> {
    let agent = agent.filter(|a| !a.trim().is_empty());
    if plugin_dir.is_none() && agent.is_none() {
        return None;
    }
    let mut options = serde_json::Map::new();
    if let Some(dir) = plugin_dir {
        options.insert(
            "plugins".to_owned(),
            json!([{"type": "local", "path": dir.to_string_lossy()}]),
        );
    }
    if let Some(name) = agent {
        options.insert("agent".to_owned(), json!(name));
    }
    Some(Value::Object(options))
}

/// The agent the adapter reports as active, from a `session/new` or
/// `session/load` reply's `configOptions` entry for `agent`. `None` when the
/// entry or its value is missing. Reads `id`/`configId` and
/// `currentValue`/`current_value`, nothing more.
fn reported_agent(raw: &Value) -> Option<&str> {
    let entry = raw.get("configOptions")?.as_array()?.iter().find(|o| {
        ["id", "configId"]
            .iter()
            .any(|k| o.get(k).and_then(Value::as_str) == Some("agent"))
    })?;
    ["currentValue", "current_value"]
        .iter()
        .find_map(|k| entry.get(k).and_then(Value::as_str))
}

/// A writer that can be closed from outside, because the connection's writer
/// thread keeps the writer it was given alive until the connection ends.
#[derive(Clone)]
struct CloseableWriter(Arc<Mutex<Option<Box<dyn Write + Send>>>>);

impl CloseableWriter {
    fn new(w: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Some(Box::new(w)))))
    }

    /// Close stdin without ever waiting: a write that is stuck on a full pipe
    /// (the adapter stopped reading) holds this mutex, and waiting for it would
    /// keep `stop` from ever reaching the kill. When busy the graceful close
    /// is skipped; the kill that follows breaks the pipe and frees the writer.
    fn close(&self) {
        match self.0.try_lock() {
            Ok(mut w) => *w = None,
            Err(std::sync::TryLockError::Poisoned(p)) => *p.into_inner() = None,
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
    }
}

impl Write for CloseableWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match lock(&self.0).as_mut() {
            Some(w) => w.write(buf),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match lock(&self.0).as_mut() {
            Some(w) => w.flush(),
            None => Ok(()),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the handshake needs, borrowed from a [`SessionSpec`].
pub(super) struct Open<'a> {
    pub cwd: &'a Path,
    pub resume: Option<&'a str>,
    pub plugin_dir: Option<&'a Path>,
    /// The harness's `--agent` name; the adapter must confirm it.
    pub agent: Option<&'a str>,
}

/// A running structured session. Call [`StructuredSession::stop`] to end it;
/// dropping it only kills the adapter process.
pub struct StructuredSession {
    session_id: String,
    config_options: Vec<ConfigOption>,
    conn: Connection,
    core: Arc<Core>,
    writer: CloseableWriter,
    process: Mutex<Option<AdapterProcess>>,
    pid: Option<u32>,
    stopped: AtomicBool,
    probe: Option<Probe>,
}

impl StructuredSession {
    /// Start the adapter, shake hands, open or resume the session and force
    /// the permission mode. Blocks for the handshake (seconds). On any
    /// failure the adapter is stopped and `events` hears nothing.
    ///
    /// `events.ended` may be called, on the thread that called `start`,
    /// just before it returns `Ok`, when the adapter died in the last moment
    /// of the start; it is never called when `start` returns `Err`.
    ///
    /// With `probe_interval` the live session is probed for a dead Claude
    /// Code that often (`probe.rs`), from a thread that may also be the one
    /// calling `events.ended`.
    ///
    /// # Errors
    /// [`SessionError`], with a `user_message`.
    pub fn start(
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
        probe_interval: Option<Duration>,
    ) -> Result<Self, SessionError> {
        let core = Core::new(events);
        let exit_core = Arc::clone(&core);
        let spawn_began = std::time::Instant::now();
        let mut process = AdapterProcess::spawn(
            &spec.adapter_program,
            &spec.cwd,
            &spec.env,
            &spec.claude_program,
            spec.priority,
            Box::new(move |code| exit_core.end(code, EndReason::Exited)),
        )
        .map_err(|e| {
            core.abandon();
            SessionError::Adapter(e)
        })?;
        let Some((stdout, stdin)) = process.take_stdio() else {
            process.kill();
            core.abandon();
            return Err(SessionError::Adapter(AdapterError::SpawnFailed(
                "no stdio".into(),
            )));
        };
        tracing::info!(
            adapter_spawn_ms = spawn_began.elapsed().as_millis(),
            "structured: adapter process spawned"
        );
        let open = Open {
            cwd: &spec.cwd,
            resume: spec.resume.as_deref(),
            plugin_dir: spec.plugin_dir.as_deref(),
            agent: spec.agent.as_deref(),
        };
        let probe = probe_interval.map(|interval| ProbeSpec {
            interval,
            harness_id: spec.harness_id.clone(),
        });
        Self::start_over_probing(&core, Some(process), stdout, stdin, &open, probe)
    }

    /// [`start`](Self::start) over any pipes, without a probe.
    #[cfg(test)]
    pub(super) fn start_over<R, W>(
        core: &Arc<Core>,
        process: Option<AdapterProcess>,
        reader: R,
        writer: W,
        open: &Open<'_>,
    ) -> Result<Self, SessionError>
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        Self::start_over_probing(core, process, reader, writer, open, None)
    }

    /// [`start`](Self::start) over any pipes; `process` is what to stop when
    /// the session ends (`None` in tests).
    pub(super) fn start_over_probing<R, W>(
        core: &Arc<Core>,
        mut process: Option<AdapterProcess>,
        reader: R,
        writer: W,
        open: &Open<'_>,
        probe: Option<ProbeSpec>,
    ) -> Result<Self, SessionError>
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let writer = CloseableWriter::new(writer);
        let conn = Connection::start(reader, writer.clone(), Box::new(Handler(Arc::clone(core))));
        match handshake(&conn, core, open) {
            Ok((session_id, config_options)) => {
                let pid = process.as_ref().map(AdapterProcess::pid);
                let mut session = Self {
                    session_id,
                    config_options,
                    conn,
                    core: Arc::clone(core),
                    writer,
                    process: Mutex::new(process),
                    pid,
                    stopped: AtomicBool::new(false),
                    probe: None,
                };
                core.arm();
                session.probe = probe.and_then(|spec| {
                    let id = session.session_id.clone();
                    Probe::start(spec, session.conn.clone(), core, id)
                });
                Ok(session)
            }
            Err(e) => {
                core.abandon();
                writer.close();
                if let Some(p) = process.as_mut()
                    && !p.close_stdin_and_wait(ABORT_WAIT)
                {
                    p.kill();
                }
                Err(e)
            }
        }
    }

    /// The Claude session id: the adapter's pick for a new session, the
    /// given one for a resumed session.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The config options the start reply listed (empty when it listed none).
    #[must_use]
    pub fn initial_config_options(&self) -> &[ConfigOption] {
        &self.config_options
    }

    /// The adapter's pid; `None` without a process (tests).
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// False once the session ended (see `SessionEvents::ended`) or `stop`
    /// began.
    #[must_use]
    pub fn is_live(&self) -> bool {
        !self.stopped.load(Ordering::SeqCst) && !self.core.is_done() && !self.conn.is_closed()
    }

    /// Queue a prompt without waiting; text and images go out unchanged. Returns
    /// the id `prompt_finished` reports.
    ///
    /// # Errors
    /// [`AcpError::Closed`] once the connection is gone.
    pub fn send_prompt(&self, text: &str, images: Vec<PromptImage>) -> Result<u64, AcpError> {
        self.conn.send_prompt(&self.session_id, text, images)
    }

    /// Answer a `permission_requested`.
    ///
    /// # Errors
    /// The request is not pending (answered, withdrawn, unknown) or the
    /// connection is closed.
    pub fn answer_permission(
        &self,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AcpError> {
        self.conn.answer_permission(request_id, outcome)
    }

    /// Answer a form the agent asked the user to fill in (#1169).
    ///
    /// # Errors
    /// As [`answer_permission`](Self::answer_permission).
    pub fn answer_elicitation(
        &self,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AcpError> {
        self.conn.answer_elicitation(request_id, outcome)
    }

    /// Ask the agent to stop the current turn; the prompt then finishes with
    /// stop reason `cancelled`.
    ///
    /// # Errors
    /// [`AcpError::Closed`] once the connection is gone.
    pub fn cancel_turn(&self) -> Result<(), AcpError> {
        self.conn.cancel(&self.session_id)
    }

    /// End the session when `error`, an answer of this session's adapter,
    /// says Claude Code is gone (#1150); returns whether it says so. `ended`
    /// then runs on the calling thread, so hold no lock it takes. The adapter
    /// is left to `stop`.
    pub(super) fn end_if_agent_gone(&self, error: &AcpError) -> bool {
        self.core.end_if_agent_gone(error)
    }

    /// Set one session option; the adapter's updated list when the reply has
    /// one (the reply is the only confirmation for `model`).
    ///
    /// # Errors
    /// The adapter's error reply or a closed connection. An error that says
    /// Claude Code is gone also ends the session.
    pub fn set_config_option(
        &self,
        config_id: &str,
        value: &str,
    ) -> Result<Option<Vec<ConfigOption>>, AcpError> {
        crate::acp::set_config_option(&self.conn, &self.session_id, config_id, value)
            .map(|reply| parse_config_options(&reply))
            .inspect_err(|e| {
                self.end_if_agent_gone(e);
            })
    }

    /// End the session: close the adapter's stdin, give it two seconds to
    /// exit, then kill its tree. Pending permission requests die with the
    /// connection. Idempotent; `ended` is reported once, as `Stopped` unless
    /// the adapter's own exit was already reported.
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        self.core.begin_stop();
        // Never blocks (see `close`). Every write or read that is blocked on
        // the adapter's pipes returns once `kill` below has ended the adapter
        // and its tree: the pipe's other end is then gone (stdin writes fail
        // with a broken pipe, the reader sees EOF), so neither the writer
        // thread nor the reading one can outlive it.
        self.writer.close();
        {
            let mut process = lock(&self.process);
            if let Some(p) = process.as_mut() {
                if !p.close_stdin_and_wait(STOP_WAIT) {
                    tracing::warn!("structured adapter did not exit on stdin close; killing it");
                }
                // After a clean exit this still ends what the job object holds.
                p.kill();
            }
        }
        self.core.end(None, EndReason::Stopped);
        // Woken by `begin_stop`; a probe never blocks on the pipe.
        if let Some(probe) = &self.probe {
            probe.join();
        }
    }
}

/// initialize, then `session/new` or `session/load`, then the forced mode.
/// Returns the session id and the config options the start reply listed.
fn handshake(
    conn: &Connection,
    core: &Arc<Core>,
    open: &Open<'_>,
) -> Result<(String, Vec<ConfigOption>), SessionError> {
    let step = |name: &'static str| move |e| SessionError::Acp(name, e);
    let began = std::time::Instant::now();
    initialize(conn, "skein", crate::build_info::version()).map_err(step("start the adapter"))?;
    let initialize_ms = began.elapsed().as_millis();
    let open_began = std::time::Instant::now();
    let cwd = open.cwd.to_string_lossy();
    let options = claude_options(open.plugin_dir, open.agent);
    let started = match open.resume {
        Some(id) => {
            let history = Arc::clone(core);
            load_session(
                conn,
                ExistingSession {
                    session_id: id,
                    cwd: &cwd,
                    mcp_servers: mcp_servers(),
                    claude_options: options,
                },
                move || history.history_replayed(),
            )
            .map_err(step("resume the conversation"))?
        }
        None => new_session(
            conn,
            NewSession {
                cwd: &cwd,
                mcp_servers: mcp_servers(),
                mode: Some(PERMISSION_MODE),
                claude_options: options,
            },
        )
        .map_err(step("open a session"))?,
    };
    // The adapter starts the default agent, silently, for a name it does not
    // know: its own report is the only proof the requested one is running.
    if let Some(requested) = open.agent.filter(|a| !a.trim().is_empty()) {
        match reported_agent(&started.raw) {
            Some(reported) if reported == requested => {}
            Some(_) => {
                return Err(SessionError::AgentNotAccepted {
                    requested: requested.to_owned(),
                });
            }
            // Fail closed: without the entry the requested agent cannot be
            // confirmed.
            None => {
                return Err(SessionError::AgentNotReported {
                    requested: requested.to_owned(),
                });
            }
        }
    }
    let mut config = parse_config_options(&started.raw).unwrap_or_default();
    let session_id = started.session_id;
    let open_ms = open_began.elapsed().as_millis();
    let mode_began = std::time::Instant::now();
    set_mode(conn, &session_id, PERMISSION_MODE).map_err(step("set the permission mode"))?;
    super::config_options::set_mode_current(&mut config, PERMISSION_MODE);
    tracing::info!(
        initialize_ms,
        open_ms,
        open_kind = if open.resume.is_some() {
            "session/load"
        } else {
            "session/new"
        },
        set_mode_ms = mode_began.elapsed().as_millis(),
        handshake_ms = began.elapsed().as_millis(),
        "structured: handshake done"
    );
    Ok((session_id, config))
}
