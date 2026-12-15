//! The harness-runner group (#794): what the `harness_*` runner commands did.
//! `Detach` is a plain function in the app, so its arm never awaits and it
//! completes under `DaemonLink::request_now`. `EnsureRunning` takes the
//! terminal's PTY event stream.

use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use skein_proto::request::RunnerRequest;
use skein_proto::{RequestName, Response};

use super::{ClientStream, Dispatcher, arg, blocking, json, missing_stream, reject_stream};
use crate::harness_runner::{EnsureError, EnsureOutcome, EnsureRequest, Refusal, SessionReport};
use crate::pty::PtyEvent;
use crate::pty::command::PtySpawnResult;
use crate::stream_sink::StreamSink;

/// What `harness_ensure_running` returns: the spawn result the client used to
/// get from `pty_spawn`, plus whether a process was started and whether it
/// has already exited.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EnsureRunningDto {
    /// False when an existing process was reused.
    started: bool,
    #[serde(flatten)]
    spawn: PtySpawnResult,
    /// The process has exited (its `Exit` event also arrives on the channel
    /// when it exited before the attach).
    exited: bool,
    exit_code: Option<u32>,
    /// Pass back to `harness_detach` so a late detach from an old view
    /// cannot clear a newer view's sink.
    attach_id: Option<u64>,
}

impl From<EnsureOutcome> for EnsureRunningDto {
    fn from(o: EnsureOutcome) -> Self {
        Self {
            started: o.started,
            spawn: o.spawn,
            exited: o.exit.is_some(),
            exit_code: o.exit.and_then(|e| e.code),
            attach_id: o.attach_id,
        }
    }
}

/// Where one ensured view stands, for the detach when its stream goes away.
enum ViewState {
    /// The ensure has not returned.
    Pending,
    Attached(u64),
    /// The stream went away (or the ensure failed): nothing to detach later.
    Closed,
}

/// `<code>: <sentence>`, so the client can branch on the code.
fn refusal_message(refusal: Refusal) -> String {
    let sentence = match refusal {
        Refusal::UnknownHarness => "no such harness in that room",
        Refusal::RoomArchived => "the room is archived",
        Refusal::NoPty => "this harness kind has no terminal",
        Refusal::NoCmd => "the harness has no command to run",
        Refusal::FolderMissing => "the room's folder does not exist",
        Refusal::RepoMismatch => "the folder holds a different repository than the room recorded",
        Refusal::StaleRecord => "the harness's command changed since the caller read it",
        Refusal::EmptyShellArgv => "the shell to run has no command",
        Refusal::Stopped => "the harness is set to stay stopped",
        Refusal::ShuttingDown => "the daemon is shutting down",
        Refusal::Structured => {
            "this harness runs in structured mode (experimental); it has no terminal"
        }
    };
    format!("{}: {sentence}", refusal.code())
}

fn error_message(e: &EnsureError) -> String {
    match e {
        EnsureError::Refused(r) => refusal_message(*r),
        EnsureError::SpawnFailed(_) => e.to_string(),
    }
}

/// The PTY sink an ensure request carries, or the error for no/other stream.
fn pty_sink(
    name: RequestName,
    stream: Option<ClientStream>,
) -> Result<Box<dyn StreamSink<PtyEvent>>, String> {
    match stream {
        Some(ClientStream::Pty(sink)) => Ok(sink),
        Some(_) => Err(format!("{name} needs a pty stream")),
        None => Err(missing_stream(name)),
    }
}

pub(super) async fn dispatch(
    d: &Dispatcher,
    name: RequestName,
    request: RunnerRequest,
    stream: Option<ClientStream>,
) -> Response {
    let runner = d.harness_runner.clone();
    if let RunnerRequest::EnsureRunning {
        room_id,
        harness_id,
        rows,
        cols,
        env_profile,
        expect_cmd,
        expect_launch,
        run_shell,
    } = request
    {
        let sink = pty_sink(name, stream)?;
        // A view whose stream goes away (a socket connection ending) is
        // detached, so no stale viewer stays (#800). A view the same
        // connection replaces by attaching again (a reloaded webview never
        // closes its old stream) is dropped by `FrameHub::attach` (#886).
        // The attach id is only known once the ensure returns.
        let view = Arc::new(Mutex::new(ViewState::Pending));
        sink.on_close(Box::new({
            let (runner, harness_id, view) = (runner.clone(), harness_id.clone(), view.clone());
            move || {
                let prior = std::mem::replace(&mut *view.lock(), ViewState::Closed);
                if let ViewState::Attached(id) = prior {
                    runner.detach_view_if(&harness_id, id);
                }
            }
        }));
        let (hook_runner, hook_harness) = (runner.clone(), harness_id.clone());
        // Async + blocking pool: the spawn probes the CLI, may start a
        // sidecar and reads the Claude transcript.
        let outcome = blocking(move || {
            runner
                .ensure_running(
                    &EnsureRequest {
                        room_id,
                        harness_id,
                        rows,
                        cols,
                        env_profile,
                        // #759: a restart is the record's `restartGen`, never a flag.
                        restart: false,
                        expect_cmd,
                        expect_launch,
                        run_shell,
                        initiator: skein_proto::harness_started::StartInitiator::View,
                    },
                    Some(sink),
                )
                .map(EnsureRunningDto::from)
                .map_err(|e| error_message(&e))
        })
        .await;
        let outcome = match outcome {
            Ok(o) => o,
            Err(e) => {
                *view.lock() = ViewState::Closed;
                return Err(e);
            }
        };
        if let Some(id) = outcome.attach_id {
            let closed = {
                let mut state = view.lock();
                let closed = matches!(*state, ViewState::Closed);
                if !closed {
                    *state = ViewState::Attached(id);
                }
                closed
            };
            if closed {
                // The stream went away while the spawn ran.
                hook_runner.detach_view_if(&hook_harness, id);
            }
        }
        return json(&outcome);
    }
    reject_stream(name, stream.as_ref())?;
    match request {
        RunnerRequest::Stop { harness_id } => {
            // Blocking (a kill), so off the executor.
            json(&blocking(move || Ok(runner.stop_harness(&harness_id))).await?)
        }
        RunnerRequest::SessionReport {
            room_id,
            harness_id,
            report,
        } => {
            let report: SessionReport = arg("harness_session_report", "report", report)?;
            // Blocking (a db write).
            json(&blocking(move || runner.report_session(&room_id, &harness_id, report)).await?)
        }
        RunnerRequest::Detach {
            harness_id,
            attach_id,
        } => json(&match attach_id {
            Some(id) => runner.detach_view_if(&harness_id, id),
            None => runner.detach_view(&harness_id),
        }),
        RunnerRequest::EnsureRunning { .. } => unreachable!("handled above"),
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &RunnerRequest) -> bool {
    match request {
        RunnerRequest::EnsureRunning { .. }
        | RunnerRequest::Stop { .. }
        | RunnerRequest::SessionReport { .. } => true,
        RunnerRequest::Detach { .. } => false,
    }
}
