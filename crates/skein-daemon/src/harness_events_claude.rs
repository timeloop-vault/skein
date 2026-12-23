//! Claude Code event-stream adapter — epic #50 L2c-1.
//!
//! Claude writes every session event to a JSONL log at
//! `~/.claude/projects/<encoded-cwd>/<sessionId>.jsonl`. Skein
//! pre-allocates `sessionId` via the `--session-id <uuid>` flag
//! (chapter 5), so we know the path without any snapshot-and-diff.
//!
//! This module tails that file and emits a small `ClaudeEvent` enum
//! the frontend translates into harness-activity phase transitions.
//! The authoritative "Claude is awaiting user input" signal is
//! `message.stop_reason` on an `assistant` row — `end_turn`,
//! `stop_sequence`, or `max_tokens` mean Claude is done and the next
//! event will be a user prompt. `tool_use` means there's more to
//! come. Reading this off the JSONL is shorter and sharper than the
//! L2b pattern-matching strategy and survives Claude TUI text
//! changes.
//!
//! Lifecycle: `ClaudeEventsManager::attach` starts watching for the
//! given (harnessId, sessionId, cwd). `detach` (or dropping the
//! manager) stops the watcher. The adapter is purely additive — if it
//! fails to attach, the harness falls back to the L2a idle heuristic
//! and nothing user-visible breaks.
//!
//! # Where things are
//!
//! | File | The question it answers |
//! |---|---|
//! | `paths.rs` | Where a session transcript lives on disk and which directories the tail must watch for it. |
//! | `adapter.rs` | Per-harness tail state: the adapter, its dead-tail bookkeeping and the registry that holds them. |
//! | `manager.rs` | `ClaudeEventsManager`, the public handle the Tauri commands drive: attach, detach, reattach. |
//! | `attach.rs` | Building an adapter from scratch and installing it, for a fresh attach and for a reattach. |
//! | `supervise.rs` | Dead-tail detection and automatic reattach, run from a background supervisor thread. |
//! | `resync.rs` | Noticing that a transcript reappeared or shrank under the tail, and recovering from it. |
//! | `tick.rs` | The main-transcript tail tick: read new bytes, parse rows, dispatch events, heartbeat. |
//! | `subagents.rs` | The subagent sidecar tail tick and the per-row subagent lifecycle helpers. |
//! | `background_tasks.rs` | Background-task state fed from every transcript row, and its reconciliation into events. |
//! | `usage_close.rs` | Writing the `api_usage` row of a last response once its transcript is quiet, attached or detached. |
//! | `persist.rs` | History scans and the batched writes of extracted actions into `harness_actions`. |
//! | `parse.rs` | One transcript row to events: initial-state derivation and the per-row parser. |

#[cfg(test)]
use skein_harness::claude::background::{BackgroundKind, OutcomeStatus};

mod adapter;
mod attach;
mod background_tasks;
mod cli_version;
mod command;
mod manager;
mod merge;
mod parse;
mod paths;
mod persist;
mod resync;
mod subagents;
mod supervise;
mod tick;
mod usage_close;

pub use attach::ProcessFreshness;
pub use command::claude_events_attach_impl;
pub use manager::{ClaudeEventsManager, ReattachOutcome};

pub use skein_proto::streams::ClaudeEvent;

#[derive(Debug)]
pub struct ClaudeEventsError(pub String);

impl std::fmt::Display for ClaudeEventsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ClaudeEventsError {}

impl ClaudeEventsError {
    fn from_err<E: std::fmt::Display>(e: E) -> Self {
        Self(e.to_string())
    }
}

#[cfg(test)]
mod background_resync_tests;
#[cfg(test)]
mod background_tests;
#[cfg(test)]
mod cli_version_tests;
#[cfg(test)]
mod concurrent_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod monitor_event_tests;
#[cfg(test)]
mod parse_tests;
#[cfg(test)]
mod persist_tests;
#[cfg(test)]
mod prompt_feed_tests;
#[cfg(test)]
mod reattach_tests;
#[cfg(test)]
mod resume_tests;
#[cfg(test)]
pub(crate) mod resync_tests;
#[cfg(test)]
mod subagent_label_tests;
#[cfg(test)]
mod subagent_tail_tests;
#[cfg(test)]
mod subagent_tests;
#[cfg(test)]
mod subagent_usage_tests;
#[cfg(test)]
mod tail_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transcript_probe_tests;
#[cfg(test)]
mod usage_close_tests;
#[cfg(test)]
mod usage_seed_tests;
