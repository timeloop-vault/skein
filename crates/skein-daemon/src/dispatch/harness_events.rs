//! The harness telemetry group (#794): what the `claude_events_*` and
//! `opencode_events_*` commands did. An attach takes the client's event
//! stream and tees it with the runner's phase sink, so the daemon's phase
//! machine hears every event the client does.

use skein_proto::request::HarnessEventsRequest;
use skein_proto::{RequestName, Response};

use super::{
    ClientStream, Dispatcher, blocking, json, missing_stream, reject_stream, spawn_guarded,
};
use crate::harness_events_claude::{ClaudeEvent, ProcessFreshness, claude_events_attach_impl};
use crate::harness_events_opencode::{
    OpencodeAttachArgs, OpencodeEvent, opencode_events_attach_impl,
};
use crate::harness_phase::sinks::Tee;
use crate::stream_sink::StreamSink;

/// The Claude event sink a claude attach carries, or the error for no/other stream.
fn claude_sink(
    name: RequestName,
    stream: Option<ClientStream>,
) -> Result<Box<dyn StreamSink<ClaudeEvent>>, String> {
    match stream {
        Some(ClientStream::Claude(sink)) => Ok(sink),
        Some(_) => Err(format!("{name} needs a claude stream")),
        None => Err(missing_stream(name)),
    }
}

/// The opencode counterpart of [`claude_sink`].
fn opencode_sink(
    name: RequestName,
    stream: Option<ClientStream>,
) -> Result<Box<dyn StreamSink<OpencodeEvent>>, String> {
    match stream {
        Some(ClientStream::Opencode(sink)) => Ok(sink),
        Some(_) => Err(format!("{name} needs an opencode stream")),
        None => Err(missing_stream(name)),
    }
}

pub(super) async fn dispatch(
    d: &Dispatcher,
    name: RequestName,
    request: HarnessEventsRequest,
    stream: Option<ClientStream>,
) -> Response {
    match request {
        HarnessEventsRequest::ClaudeAttach {
            harness_id,
            room_id,
            session_id,
            cwd,
            fresh_process,
        } => {
            let sink = claude_sink(name, stream)?;
            let log_harness_id = harness_id.clone();
            // A new attach replaces the daemon's own adapter, so its
            // phase translator is told first and fed beside the client's channel.
            let phase_sink = d.harness_runner.claude_phase_sink(&harness_id);
            d.harness_runner.phase().claude_attached(&harness_id);
            // #854: the daemon knows when the process was spawned; the
            // client's flag is only the fallback.
            let freshness = ProcessFreshness {
                fresh_process,
                spawned_at_ms: d.harness_runner.spawned_at_ms(&harness_id),
            };
            let manager = d.claude.clone();
            // Async: on first attach the manager reads the whole existing
            // JSONL file to derive the current phase and backfill actions
            // (#80) before it starts tailing, which is real disk I/O.
            let join_result = spawn_guarded(move || {
                claude_events_attach_impl(
                    &manager,
                    harness_id,
                    room_id,
                    &session_id,
                    &cwd,
                    freshness,
                    Tee::new(sink, phase_sink),
                )
            })?
            .await;
            match join_result {
                Ok(result) => json(&result?),
                Err(join_error) => {
                    // The blocking closure panicked — `attach`'s own error
                    // path never runs, so without this the frontend just sees
                    // its request hang, then error out with no explanation.
                    tracing::warn!(
                        harness_id = %log_harness_id,
                        error = %join_error,
                        "claude_events_attach: spawn_blocking join failed (panic inside attach?)"
                    );
                    Err(join_error.to_string())
                }
            }
        }
        HarnessEventsRequest::ClaudeDetach { harness_id }
        | HarnessEventsRequest::OpencodeDetach { harness_id } => {
            reject_stream(name, stream.as_ref())?;
            release_events(d, harness_id).await
        }
        HarnessEventsRequest::ClaudeReattach { harness_id } => {
            reject_stream(name, stream.as_ref())?;
            tracing::info!(harness_id, "claude_events_reattach: called");
            let log_harness_id = harness_id.clone();
            let manager = d.claude.clone();
            // `spawn_blocking`: a dead tail actually being reattached runs a
            // full `attach_at`'s worth of disk I/O (`scan_history` over the
            // whole transcript).
            let join_result = spawn_guarded(move || manager.reattach(&harness_id))?.await;
            match join_result {
                Ok(Ok(outcome)) => {
                    tracing::info!(
                        harness_id = %log_harness_id,
                        ?outcome,
                        "claude_events_reattach: done"
                    );
                    json(&outcome)
                }
                Ok(Err(e)) => {
                    tracing::warn!(
                        harness_id = %log_harness_id,
                        error = %e,
                        "claude_events_reattach: failed"
                    );
                    Err(e.to_string())
                }
                Err(join_error) => {
                    // The blocking closure panicked — mirrors the claude
                    // attach's identical handling.
                    tracing::warn!(
                        harness_id = %log_harness_id,
                        error = %join_error,
                        "claude_events_reattach: spawn_blocking join failed (panic inside reattach?)"
                    );
                    Err(join_error.to_string())
                }
            }
        }
        HarnessEventsRequest::OpencodeAttach {
            harness_id,
            room_id,
            cwd,
            port,
            session_id,
            sidecar_generation,
        } => {
            let sink = opencode_sink(name, stream)?;
            let phase_sink = d.harness_runner.opencode_phase_sink(&harness_id);
            // #854: an attach to the server the runner spawned had its own
            // adapter since the spawn, so it rejoins and must not baseline to
            // idle. A different port is a new process (#517).
            let rejoin = d
                .harness_runner
                .opencode_target(&harness_id)
                .is_some_and(|t| t.is_rejoin(port, sidecar_generation));
            d.harness_runner
                .phase()
                .opencode_attached(&harness_id, sidecar_generation.is_some());
            // Not on the blocking pool: the manager calls `tokio::spawn`
            // internally for the SSE reader, which needs a runtime context.
            json(&opencode_events_attach_impl(
                &d.opencode,
                &d.sidecars,
                OpencodeAttachArgs {
                    harness_id,
                    room_id,
                    cwd,
                    port,
                    session_id,
                    sidecar_generation,
                    rejoin,
                },
                Tee::new(sink, phase_sink),
            )?)
        }
    }
}

/// The client's event channel is going away. The runner swaps in its own
/// row-writing adapter when it still has the harness (#731), otherwise the
/// tail is stopped. Blocking: the swap re-attaches (reads the transcript).
async fn release_events(d: &Dispatcher, harness_id: String) -> Response {
    let runner = d.harness_runner.clone();
    json(
        &blocking(move || {
            runner.release_events(&harness_id);
            Ok(())
        })
        .await?,
    )
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &HarnessEventsRequest) -> bool {
    match request {
        HarnessEventsRequest::ClaudeAttach { .. }
        | HarnessEventsRequest::ClaudeDetach { .. }
        | HarnessEventsRequest::ClaudeReattach { .. }
        | HarnessEventsRequest::OpencodeDetach { .. } => true,
        HarnessEventsRequest::OpencodeAttach { .. } => false,
    }
}
