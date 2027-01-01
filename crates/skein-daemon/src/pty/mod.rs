//! PTY layer — wraps `portable-pty` so the rest of the app sees an
//! event-stream handle keyed by an opaque id.
//!
//! Each spawn runs four OS threads:
//!   - The reader thread does the blocking PTY `read()` and forwards
//!     raw bytes over an mpsc channel; it never calls a sink itself, so
//!     `recv_timeout` elsewhere can do the batching.
//!   - The frame scheduler thread drains that channel into the PTY's
//!     `FrameHub` engine and decides when to cut a frame (#760): a chunk
//!     arriving after a quiet spell is cut immediately, so keystroke echo
//!     isn't delayed, but a sustained firehose (`cargo build` and
//!     friends) accumulates and is cut at most once per tick. It cuts
//!     whatever is pending when the reader disconnects, before it exits.
//!   - The writer thread (#171 slice d) owns the PTY's stdin and drains
//!     a `Vec<u8>` channel that `PtyManager::write` only ever sends on.
//!     The blocking `write_all`/`flush` used to happen under the
//!     manager-wide lock, so a child that stopped reading stdin (a full
//!     tty input queue) blocked that write forever and froze
//!     resize/kill/spawn for every *other* PTY too — see
//!     `spawn_pty_writer`.
//!   - The waiter thread blocks on the OS process handle via
//!     `child.wait()` and emits `PtyEvent::Exit` the moment the child
//!     dies — naturally (Claude `/exit`) or via `kill`.
//!
//! The waiter is load-bearing on Windows: `ConPTY` keeps the reader
//! pipe open after the child exits, so the read loop alone would never
//! see EOF on a natural exit. Watching the process handle independently
//! gets us the exit signal regardless. Ordering the scheduler's
//! trailing frame ahead of `PtyEvent::Exit` is **guaranteed**
//! when the scheduler finishes draining within 250 ms of `child.wait()`
//! returning — it drops a `Sender<()>` on exit, and the waiter's
//! `recv_timeout` on the paired receiver returns the instant that
//! happens, almost always far under the bound. Past 250 ms it degrades
//! to **best-effort**, same as before: a background grandchild can hold
//! the PTY open on Unix, and on Windows `ConPTY` may not have EOF'd the
//! reader yet, so the waiter gives up waiting and emits `Exit` anyway
//! rather than hang forever.

mod attach;
pub mod command;
pub mod engine;
pub mod env;
pub mod frames;
#[cfg(unix)]
mod login_shell;
pub mod observer;
pub mod opencode;
pub mod opencode_prepare;
mod output;
mod output_path;
mod preview;
mod priority;
mod probe;
pub mod procscan;
pub mod redraw;
mod sidecar;
mod tree;

use engine::Modes;
use env::apply_env;
use output::spawn_pty_writer;
use output_path::{OutputInit, PtyOutput, SharedMaster, spawn_pump, spawn_reader};
use preview::windows_resolved_program;
use probe::probe_result;

pub use attach::{AttachOutcome, ExitRecord};
pub use observer::PtyObserver;
pub use preview::{EnvPreview, env_preview, harness_program_lookup, resolve_program};
#[cfg(not(target_os = "windows"))]
pub use probe::probe_shell;
pub use probe::{login_shell_path, prewarm_probe, reprobe};
pub use sidecar::{StructuredEnv, sidecar_env, structured_claude_env};

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use portable_pty::{ChildKiller, CommandBuilder, PtySize, native_pty_system};

use crate::agent_endpoint::HarnessIdentity;
use crate::harness_config::HarnessConfig;
use crate::harness_kind::HarnessKind;
use crate::spawn_settings::SpawnSettings;
use crate::stream_sink::StreamSink;

pub use skein_proto::streams::PtyEvent;

/// Errors a PTY operation can produce. Stringly-typed because they all
/// flow back to the frontend as `Result<_, String>` anyway.
///
/// `portable-pty` uses `anyhow::Error` (which does not implement
/// `std::error::Error` due to its blanket impl), so we collapse via
/// `to_string` at the call site rather than impl `From<E: Error>`.
#[derive(Debug)]
pub struct PtyError(pub String);

impl std::fmt::Display for PtyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PtyError {}

impl PtyError {
    fn from_err<E: std::fmt::Display>(e: E) -> Self {
        Self(e.to_string())
    }
}

/// One live PTY. We hold the master (the hub holds only a weak handle, to
/// resize through) so dropping the entry closes it, a channel to the
/// dedicated writer thread for stdin (#171d — `write` never touches the
/// PTY's own I/O), and the killer so closing the harness doesn't leak
/// the child.
struct Pty {
    #[allow(dead_code, reason = "owns the master: dropping the entry closes it")]
    master: SharedMaster,
    writer_tx: mpsc::Sender<Vec<u8>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// The child's whole process tree (#190); `None` when it could not be
    /// attached, and then only the child itself is killed.
    tree: Option<skein_procprio::ProcessTree>,
    /// The child's OS pid, kept so #517 can scan its descendants.
    pid: Option<u32>,
    /// #1080: the child's Claude store is the daemon's own `~/.claude`.
    daemon_claude_store: bool,
    /// The opencode sidecar (#676) this PTY's TUI is attached to; killing
    /// the PTY ends that generation too.
    sidecar: Option<SidecarBinding>,
    /// Where this PTY's events go (#731): its frame hub.
    out: PtyOutput,
}

/// Runs on the waiter thread with the child's exit code.
pub type ExitHook = Box<dyn FnOnce(Option<u32>) + Send>;

/// Adapts a closure to the sink trait for [`PtyManager::spawn`].
struct FnSink<F>(F);

impl<F: Fn(PtyEvent) + Send + Sync + 'static> StreamSink<PtyEvent> for FnSink<F> {
    fn send(&self, item: PtyEvent) -> Result<(), String> {
        (self.0)(item);
        Ok(())
    }
}

/// `(harness id, generation)` of an opencode sidecar a PTY is bound to.
pub type SidecarBinding = (String, u64);

fn binding_matches(binding: Option<&SidecarBinding>, harness_id: &str, generation: u64) -> bool {
    binding.is_some_and(|(h, g)| h == harness_id && *g == generation)
}

#[cfg(test)]
mod binding_tests {
    use super::binding_matches;

    #[test]
    fn binding_matches_only_the_exact_harness_and_generation() {
        let b = ("h".to_owned(), 2);
        assert!(binding_matches(Some(&b), "h", 2));
        assert!(!binding_matches(Some(&b), "h", 3));
        assert!(!binding_matches(Some(&b), "g", 2));
        assert!(!binding_matches(None, "h", 2));
    }
}

/// What `spawn` reports back about the environment it built.
pub struct SpawnOutcome {
    /// Whether #215's config injection was non-empty.
    pub injected: bool,
    /// Whether this Hermes harness has working hook telemetry (#625);
    /// false for every other kind.
    pub hermes_hooks: bool,
    /// Whether `CLAUDE_CODE_DISABLE_MOUSE_CLICKS` is truthy in the final
    /// spawn environment (#401).
    pub mouse_clicks_disabled: bool,
    /// The env profile actually applied (#615); `None` when none was.
    pub env_profile: Option<String>,
}

/// One spawn's inputs. A struct rather than six positional parameters
/// because `cmd`/`cwd` and `rows`/`cols` are trivially swappable at a
/// call site and the compiler would not notice.
pub struct SpawnRequest<'a> {
    pub id: String,
    pub cmd: &'a [String],
    pub cwd: &'a Path,
    pub rows: u16,
    pub cols: u16,
    pub settings: &'a SpawnSettings,
    /// How this harness reaches its room's review (#213). `None` when
    /// the agent API failed to bind — better no variables at all than
    /// four pointing at a dead port.
    pub agent: Option<&'a HarnessIdentity>,
    /// The harness kind, so #215 knows which CLI's configuration
    /// mechanism to use. Taken from the harness record rather than
    /// inferred from `cmd`, because the two can legitimately disagree:
    /// a `claude` harness whose command the user swapped for a shell is
    /// still a `claude` harness.
    pub kind: HarnessKind,
    /// The shipped config bundle that teaches the agent CLIs about the
    /// review API (#215). `None` outside the app (tests, preview).
    pub harness_config: Option<&'a HarnessConfig>,
    /// The harness's own env-profile override (#615); `None` follows the
    /// global active profile.
    pub env_profile: Option<&'a str>,
    /// Variables put into the child env after `apply_env` and never
    /// logged (the sidecar's `OPENCODE_PASSWORD`, #676). Deliberately not
    /// part of `injection.env`, which is.
    pub secret_env: Vec<(String, String)>,
    /// The sidecar this PTY is bound to, recorded for `kill`.
    pub sidecar: Option<SidecarBinding>,
}

/// #164: refuse a spawn whose cwd doesn't exist (or isn't a directory)
/// rather than let the OS silently fall back to some ancestor — the
/// symptom that sent a harness to `C:\` when its worktree had been
/// removed out from under it.
fn check_cwd(cwd: &Path) -> Result<(), PtyError> {
    match std::fs::metadata(cwd) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(PtyError(format!(
            "working directory is not a directory: {}",
            cwd.display()
        ))),
        Err(_) => Err(PtyError(format!(
            "working directory does not exist: {}",
            cwd.display()
        ))),
    }
}

/// Cloning shares the same PTYs (it clones the `Arc`), so the harness runner
/// (#731) and the managed state drive one set.
#[derive(Default, Clone)]
pub struct PtyManager {
    inner: Arc<Mutex<HashMap<String, Pty>>>,
}

impl PtyManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawn `req.cmd` (argv-style) inside `req.cwd` with the given
    /// terminal dimensions. `on_event` is called from the reader and
    /// waiter threads — once per output chunk and once on child exit.
    /// Must be `Send + Sync` because both threads share access via an
    /// `Arc`.
    ///
    /// `req.cwd` is enforced, never an OS fallback (#164): a cwd that no
    /// longer exists (a removed worktree, say) fails the spawn instead
    /// of silently landing the child in whatever ancestor directory the
    /// OS falls back to.
    ///
    /// The id in `req` is what you pass to `write` / `resize` / `kill`.
    /// Returns whether #215's config injection was non-empty for this
    /// spawn — the frontend's #238 nudge gate needs to know, and
    /// computing it a second time on the caller's side would risk
    /// drifting from what this function actually injected.
    pub fn spawn<F>(&self, req: SpawnRequest<'_>, on_event: F) -> Result<SpawnOutcome, PtyError>
    where
        F: Fn(PtyEvent) + Send + Sync + 'static,
    {
        self.spawn_with_sink(req, Some(Box::new(FnSink(on_event))), None, None)
    }

    /// [`spawn`](Self::spawn) with a replaceable sink (#731). `sink` is
    /// the first attached sink, or `None` to start unattended; `on_exit`
    /// runs on the waiter thread when the child exits, before the sink is
    /// told and whether or not one is attached. `observer` (#732) hears
    /// `started` once the child exists, then every output chunk and the
    /// exit, attached or not.
    pub fn spawn_with_sink(
        &self,
        req: SpawnRequest<'_>,
        sink: Option<Box<dyn StreamSink<PtyEvent>>>,
        on_exit: Option<ExitHook>,
        observer: Option<Arc<dyn PtyObserver>>,
    ) -> Result<SpawnOutcome, PtyError> {
        let SpawnRequest {
            id,
            cmd,
            cwd,
            rows,
            cols,
            settings,
            agent,
            kind,
            harness_config,
            env_profile,
            secret_env,
            sidecar,
        } = req;
        check_cwd(cwd)?;
        let Some((program, stored_args)) = cmd.split_first() else {
            return Err(PtyError("pty_spawn: empty cmd".into()));
        };

        // #215: what Skein appends so this harness's agent can reach the
        // review API without the user configuring anything. Computed
        // once — the Windows re-resolution below rebuilds the command
        // and must not recompute it into something different.
        // A spawn bound to the v2 sidecar is the v2 TUI (#695); everything
        // else, a post-exit shell included, keeps the v1 file.
        let shape = if sidecar.is_some() {
            crate::harness_config::OpencodeConfigShape::V2
        } else {
            crate::harness_config::OpencodeConfigShape::V1
        };
        let injection = crate::harness_config::injection_for(
            kind,
            program,
            harness_config,
            settings,
            agent,
            shape,
        );
        let mut injected = !injection.is_empty();
        let mut hermes_hooks = false;
        // #569: Claude Code preferences from Skein's own Settings. Not
        // part of `injection`, so they never count toward `injected`.
        // #900: plus Skein's status line wrapper, in the same `--settings`.
        let statusline = crate::harness_config::statusline_plan(
            kind,
            program,
            harness_config,
            settings,
            agent,
            cwd,
        );
        let claude_settings = crate::harness_config::claude_settings_args(
            kind,
            program,
            settings,
            statusline.as_ref(),
        );
        let args: Vec<String> = stored_args
            .iter()
            .cloned()
            .chain(injection.args.iter().cloned())
            .chain(claude_settings.iter().cloned())
            .collect();

        tracing::info!(
            id = %id,
            cmd = ?cmd,
            cwd = %cwd.display(),
            rows,
            cols,
            kind = %kind,
            "pty_spawn"
        );
        // Separate line, and only when there is something to say: this
        // is what you grep for when an agent turns out to have no
        // review tools. `cmd` above is the *stored* argv, so without
        // this the log would describe a command the child never got.
        if !injection.is_empty() {
            tracing::info!(
                id = %id,
                kind = %kind,
                args = ?injection.args,
                env = ?injection.env,
                "pty_spawn harness config injected"
            );
        }
        if !claude_settings.is_empty() {
            tracing::info!(
                id = %id,
                args = ?claude_settings,
                "pty_spawn claude settings passed"
            );
        }

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(PtyError::from_err)?;

        let mut builder = CommandBuilder::new(program);
        for arg in &args {
            builder.arg(arg);
        }
        builder.cwd(cwd);

        let mut applied = apply_env(
            &mut builder,
            settings,
            probe_result(),
            agent,
            &injection,
            env_profile,
        );

        // #207: `portable-pty` resolves the program itself, and on
        // Windows it prefers an extensionless `dir\name` over every
        // PATHEXT candidate — for an npm-installed harness that is the
        // `#!/bin/sh` shim, which `CreateProcessW` rejects outright.
        // Redo the lookup our way against the `PATH` the child will
        // actually get, then re-apply the environment to the rebuilt
        // command so the two can't drift. The probe is reused rather
        // than re-read: it is the same spawn, and `probe_result` can
        // block.
        if let Some(exe) = windows_resolved_program(program, &applied.path) {
            tracing::info!(id = %id, program, exe = %exe, "pty_spawn resolved program");
            let mut rebuilt = CommandBuilder::new(&exe);
            for arg in &args {
                rebuilt.arg(arg);
            }
            rebuilt.cwd(cwd);
            applied = apply_env(
                &mut rebuilt,
                settings,
                applied.probe.clone(),
                agent,
                &injection,
                env_profile,
            );
            builder = rebuilt;
        }
        // After `apply_env` (and the Windows rebuild above), so neither
        // can drop them; never logged.
        // A bound (v2) TUI must not inherit a server password either.
        if sidecar.is_some() {
            sidecar::strip_password_vars(&mut builder);
        }
        for (key, value) in &secret_env {
            builder.env(key, value);
        }
        // #900: the user's own status line, for the wrapper to run. Only
        // `kind`s that got the wrapper set it; every other spawn removes it.
        env::apply_statusline_env(
            &mut builder,
            statusline.as_ref().and_then(|p| p.user_command()),
        );

        // #626: Hermes has no session-scoped injection; its review tools
        // live in the `skein` profile's config file. Make that ready
        // against the final command, and let the file decide `injected`.
        if kind == crate::harness_kind::HarnessKind::Hermes
            && agent.is_some()
            && crate::harness_config::program_is(program, "hermes")
        {
            let launch =
                windows_resolved_program(program, &applied.path).unwrap_or_else(|| program.clone());
            let prepared = crate::hermes_profile::prepare::prepare_for_spawn(
                &mut builder,
                &launch,
                stored_args,
                settings,
                harness_config,
            );
            injected = prepared.injected;
            hermes_hooks = prepared.hooks;
        }

        tracing::info!(
            id = %id,
            probe = %applied.probe.describe(),
            stripped = applied.stripped.len(),
            login_env = applied.login_env_keys.len(),
            env_profile = ?applied.env_profile,
            path = %applied.path.to_string_lossy(),
            "pty_spawn resolved environment"
        );

        let daemon_claude_store = env::uses_daemon_claude_store(&builder);
        let mut child = pair.slave.spawn_command(builder).map_err(|e| {
            tracing::error!(id = %id, cmd = ?cmd, error = %e, "pty_spawn child spawn failed");
            PtyError::from_err(e)
        })?;
        let killer = child.clone_killer();
        let pid = child.process_id();
        // Before the priority change: it narrows the window in which the child's own children escape the tree.
        let tree = tree::attach(&id, pid);
        priority::apply(&id, pid, settings.child_priority());

        // Drop the slave handle so EOF reaches the read end correctly
        // when the child exits *and* the master is closed. (On Windows
        // `ConPTY` the reader still won't see EOF on a natural exit until
        // the master is dropped, which is why we have a separate waiter
        // thread below.)
        drop(pair.slave);

        let reader = pair.master.try_clone_reader().map_err(PtyError::from_err)?;
        let writer = pair.master.take_writer().map_err(PtyError::from_err)?;

        // #171d: the writer thread owns `writer` from here on; `write`
        // only ever sends on this channel, never touches the PTY's I/O.
        let writer_tx = spawn_pty_writer(id.clone(), writer);

        // #731: every event goes through the output, attached before the
        // reader starts so no output is lost (#732: the observer hears
        // `started` first): the frame hub (#760), the master shared so it
        // can resize the PTY.
        let master = Arc::new(Mutex::new(pair.master));
        let out = PtyOutput::build(OutputInit {
            rows,
            cols,
            sink,
            observer,
            injected,
            writer_tx: writer_tx.clone(),
            master: Arc::clone(&master),
        });
        let out_waiter = out.clone();

        // #171b: the raw reader only moves bytes off the PTY as fast as
        // the OS delivers them; it never calls a sink itself. The pump
        // thread below decides when events go out, via `recv_timeout`.
        let (raw_tx, raw_rx) = mpsc::channel::<Vec<u8>>();
        spawn_reader(id.clone(), reader, raw_tx);

        // #171: the pump drops this the moment it has flushed everything
        // pending and is about to exit, so the waiter thread below can hear
        // "drained" without a fixed sleep.
        let (done_tx, done_rx) = mpsc::channel::<()>();
        spawn_pump(id.clone(), raw_rx, &out, done_tx);

        let exit_id = id.clone();
        thread::spawn(move || {
            // Blocks on the OS process handle — returns the moment the
            // child dies, regardless of pipe state. This is the *only*
            // reliable way to detect a natural exit on Windows `ConPTY`.
            let code = child.wait().ok().map(|s| s.exit_code());
            tracing::info!(id = %exit_id, code = ?code, "pty exit");
            // #171: wait for the scheduler to signal it has flushed
            // every pending byte, bounded so a stream that never
            // naturally closes can't stall `Exit` forever. This
            // replaces the old unconditional 250 ms sleep — Chapter 7
            // phase 2's data-flush timeout, mirroring VS Code's
            // ShutdownConstants.DataFlushTimeout (see
            // microsoft/node-pty#72) — with the same 250 ms upper
            // bound, so this path is never *slower* than before, only
            // usually much faster: `Err(Disconnected)` means the
            // scheduler already drained and exited, so `Exit` fires
            // immediately instead of waiting out the rest of the bound.
            //
            // A real timeout still happens: on Windows `ConPTY` the
            // read pipe stays open until the master is dropped, so the
            // reader may not have seen EOF yet, and on Unix a
            // backgrounded grandchild can hold the PTY slave open
            // indefinitely. Past the bound this degrades to the old
            // best-effort behaviour and emits `Exit` regardless —
            // trailing output can still be lost, exactly as before.
            match done_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    tracing::warn!(
                        id = %exit_id,
                        "pty exit: frame scheduler still draining after 250ms, emitting Exit anyway"
                    );
                }
            }
            // The hook runs whether or not a sink is attached.
            if let Some(hook) = on_exit {
                hook(code);
            }
            out_waiter.exit(code);
        });

        let pty = Pty {
            master,
            writer_tx,
            killer,
            tree,
            pid,
            daemon_claude_store,
            sidecar,
            out,
        };
        self.inner.lock().insert(id, pty);
        Ok(SpawnOutcome {
            injected,
            hermes_hooks,
            mouse_clicks_disabled: applied.mouse_clicks_disabled,
            env_profile: applied.env_profile,
        })
    }

    /// Enqueue `data` for the PTY's dedicated writer thread (#171d).
    /// Only ever sends on the channel — never does I/O itself — so a
    /// child that has stopped reading stdin cannot block this call, nor
    /// the manager-wide lock it briefly holds.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), PtyError> {
        self.write_from(id, None, data)
    }

    /// [`write`](Self::write) on behalf of viewer `viewer` (input makes that
    /// viewer the size owner, focus reports alone do not). `None` is
    /// ownership-neutral.
    pub fn write_from(&self, id: &str, viewer: Option<u64>, data: &[u8]) -> Result<(), PtyError> {
        if let Some(viewer) = viewer
            && let Some(out) = self.output(id)
        {
            out.input(viewer, data);
        }
        let map = self.inner.lock();
        let pty = map
            .get(id)
            .ok_or_else(|| PtyError(format!("pty_write: no pty with id {id}")))?;
        pty.writer_tx
            .send(data.to_vec())
            .map_err(|_| PtyError(format!("pty_write: writer closed for id {id}")))
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<(), PtyError> {
        self.resize_from(id, None, rows, cols)
    }

    /// [`resize`](Self::resize) as viewer `viewer` reports it. The hub
    /// decides; a size that is only recorded (a non-owner's) is not an error.
    pub fn resize_from(
        &self,
        id: &str,
        viewer: Option<u64>,
        rows: u16,
        cols: u16,
    ) -> Result<(), PtyError> {
        let out = self.output_or(id, "pty_resize")?;
        out.resize(viewer, rows, cols);
        Ok(())
    }

    /// The size the PTY has, when `viewer` is the one it follows (#842): the
    /// size a view set. `None` for a non-owner, an unknown viewer or PTY.
    pub fn owner_size(&self, id: &str, viewer: u64) -> Option<(u16, u16)> {
        self.output(id)?.owner_grid(viewer)
    }

    /// Ask for a full redraw for viewer `viewer`.
    pub fn request_redraw(&self, id: &str, viewer: u64) -> bool {
        self.output(id).is_some_and(|o| o.request_redraw(viewer))
    }

    /// The PTY child's OS pid, if the PTY exists and the OS reported one.
    pub fn pid(&self, id: &str) -> Option<u32> {
        self.inner.lock().get(id).and_then(|p| p.pid)
    }

    /// #1080: whether the child's Claude store is the daemon's own
    /// `~/.claude`. `None` when there is no such PTY.
    pub fn uses_daemon_claude_store(&self, id: &str) -> Option<bool> {
        self.inner.lock().get(id).map(|p| p.daemon_claude_store)
    }

    /// Kill (without removing the entry) every PTY bound to this sidecar
    /// generation, each one's whole process tree (#190), so the waiter thread still emits the normal `Exit` and
    /// the pane goes through its usual exited state. Returns how many.
    pub fn terminate_bound(&self, harness_id: &str, generation: u64) -> usize {
        let mut map = self.inner.lock();
        let mut n = 0;
        for (id, pty) in map.iter_mut() {
            if binding_matches(pty.sidecar.as_ref(), harness_id, generation) {
                let exited = pty.out.exited().is_some();
                tree::kill(id, pty.tree.as_ref(), &mut *pty.killer, exited);
                n += 1;
            }
        }
        n
    }

    /// Append a pane notice (#809) to every PTY bound to this sidecar
    /// generation: queued until the child exits, or at once when it already
    /// has. Returns how many took it.
    pub fn append_notice_bound(&self, harness_id: &str, generation: u64, bytes: &[u8]) -> usize {
        let outs: Vec<PtyOutput> = self
            .inner
            .lock()
            .values()
            .filter(|p| binding_matches(p.sidecar.as_ref(), harness_id, generation))
            .map(|p| p.out.clone())
            .collect();
        for o in &outs {
            o.append_notice(bytes);
        }
        outs.len()
    }

    /// Add `sink` as a viewer of the PTY. If the child has already exited
    /// the sink is sent `Exit` at once.
    pub fn attach(
        &self,
        id: &str,
        sink: Box<dyn StreamSink<PtyEvent>>,
    ) -> Result<AttachOutcome, PtyError> {
        Ok(self.attach_viewer(id, sink, None)?.0)
    }

    /// [`attach`](Self::attach), also returning the attachment's id.
    pub fn attach_tracked(
        &self,
        id: &str,
        sink: Box<dyn StreamSink<PtyEvent>>,
    ) -> Result<(AttachOutcome, u64), PtyError> {
        self.attach_viewer(id, sink, None)
    }

    /// [`attach_tracked`](Self::attach_tracked) with the viewer's size.
    pub fn attach_viewer(
        &self,
        id: &str,
        sink: Box<dyn StreamSink<PtyEvent>>,
        size: Option<(u16, u16)>,
    ) -> Result<(AttachOutcome, u64), PtyError> {
        Ok(self.output_or(id, "pty_attach")?.attach(sink, size))
    }

    /// The id of the PTY's current attachment (`None`: no sink or no PTY).
    pub fn attach_id(&self, id: &str) -> Option<u64> {
        self.output(id)?.attach_id()
    }

    /// How many live viewers the PTY's frame hub holds (0 for an unknown id).
    pub fn viewer_count(&self, id: &str) -> usize {
        self.output(id).map_or(0, |o| o.viewer_count())
    }

    /// Clear the PTY's sink only if `attach_id` is still the current
    /// attachment. Returns whether it was cleared.
    pub fn detach_if(&self, id: &str, attach_id: u64) -> bool {
        self.output(id).is_some_and(|o| o.detach_if(attach_id))
    }

    /// Clear the PTY's sink. The child, its threads and the entry are
    /// untouched. Returns whether a sink was attached (false too for an
    /// unknown id).
    pub fn detach(&self, id: &str) -> bool {
        self.output(id).is_some_and(|o| o.detach())
    }

    /// The entry exists and the child has not exited.
    pub fn is_alive(&self, id: &str) -> bool {
        self.inner
            .lock()
            .get(id)
            .is_some_and(|p| p.out.exited().is_none())
    }

    /// `Some(code)` once the child has exited; `None` while it runs or
    /// when there is no such PTY.
    pub fn exit_code(&self, id: &str) -> Option<ExitRecord> {
        self.inner.lock().get(id).and_then(|p| p.out.exited())
    }

    /// The text of each row of the engine's screen. `None` for an unknown id
    /// (#809).
    pub fn screen_text(&self, id: &str) -> Option<Vec<String>> {
        self.output(id).map(|o| o.screen_text())
    }

    /// The engine's terminal modes. `None` for an unknown id (#809).
    pub fn modes(&self, id: &str) -> Option<Modes> {
        self.output(id).map(|o| o.modes())
    }

    fn output(&self, id: &str) -> Option<PtyOutput> {
        self.inner.lock().get(id).map(|p| p.out.clone())
    }

    fn output_or(&self, id: &str, what: &str) -> Result<PtyOutput, PtyError> {
        self.output(id)
            .ok_or_else(|| PtyError(format!("{what}: no pty with id {id}")))
    }

    /// Best-effort: ends the child and its whole process tree (#190); if the
    /// child has already exited, the child kill is a no-op.
    ///
    /// Removing the `Pty` drops `writer_tx`, which is the writer
    /// thread's own shutdown signal (#171d) — but this deliberately does
    /// not join it. A writer wedged on a `write_all` to a child that
    /// stopped reading stdin may never wake up; `kill` must return
    /// regardless.
    ///
    /// The entry is removed under the manager lock; the teardown (tree
    /// kill, then dropping the `Pty`, which closes the console) runs after
    /// the lock is released, because closing a `ConPTY` can block and every
    /// other manager call would wait behind it (#839).
    ///
    /// Returns the sidecar binding the PTY had, so the caller can end
    /// that generation (#676).
    pub fn kill(&self, id: &str) -> Option<SidecarBinding> {
        let mut pty = self.inner.lock().remove(id)?;
        let exited = pty.out.exited().is_some();
        tree::kill(id, pty.tree.as_ref(), &mut *pty.killer, exited);
        pty.sidecar.take()
    }
}

#[cfg(test)]
mod cwd_tests;

#[cfg(test)]
mod thread_tests;

#[cfg(test)]
mod frames_notice_pty_tests;
#[cfg(test)]
mod frames_pty_tests;
#[cfg(test)]
mod kill_lock_tests;
#[cfg(test)]
mod observer_pty_tests;
#[cfg(test)]
mod sink_pty_tests;
#[cfg(test)]
mod tree_tests;

#[cfg(all(test, unix))]
mod tests;

#[cfg(all(test, unix))]
mod login_shell_tests;

// Deliberately not inside the `#[cfg(all(test, unix))]` module above:
// #207 is a Windows bug, and a Windows bug guarded by Unix-only tests
// is how it shipped. Everything here runs on both.
/// The #213 spawn environment. Its own module because it must run on
/// Windows too — that is the daily-driver platform, and the variables
/// below are the only thing that gets a harness to the review at all.
#[cfg(test)]
mod agent_env_tests;
#[cfg(test)]
mod structured_env_tests;

#[cfg(test)]
mod launch_tests;

#[cfg(test)]
mod login_env_tests;

#[cfg(test)]
mod env_profile_tests;

#[cfg(test)]
mod appimage_env_tests;

/// The default `LANG` is macOS-only, and so are its tests.
#[cfg(all(test, target_os = "macos"))]
mod locale_tests;

/// `rows` and `cols` raised to what the terminal engine accepts (#842).
#[must_use]
pub(crate) fn clamp_size(rows: u16, cols: u16) -> (u16, u16) {
    (rows.max(engine::MIN_ROWS), cols.max(engine::MIN_COLS))
}
