//! The normalisation applied to stored rooms once per process (#785), as the
//! first fill takes them from sqlite into the store. It replaces the boot
//! preparation pass: pure, no probe, no process check, no `session_id`
//! change. What the spawn derives from the record (resume or fresh, stale
//! session ids, the port) is the spawn's business (#752).
//!
//! Per harness with a `cmd`:
//!
//! 1. A claude/opencode/hermes harness in shell mode goes back to its tool
//!    (`return_to_tool`, #745): the previous skeind's shell died with it, and
//!    so did any #517 claim. `session_id` stays.
//! 2. Otherwise, for those kinds, a `shell_claim` on a record that is not in
//!    shell mode is dropped.
//! 3. An opencode harness in tool mode loses the `--port`, `--hostname` and
//!    `--continue` arguments older builds stored in `cmd` (#754).
//!
//! Idempotent; archived rooms included; every other kind is left alone.

use skein_proto::harness_kind::HarnessKind;
use skein_proto::rooms::{Harness, Room};

use crate::harness_argv::return_to_tool;

/// Normalise `rooms` in place and return the ids of the rooms it changed.
pub fn normalize_loaded(rooms: &mut [Room]) -> Vec<String> {
    let mut changed = Vec::new();
    for room in rooms {
        let mut touched = false;
        for h in &mut room.harnesses {
            if h.cmd.is_some() {
                touched |= normalize_harness(h);
            }
        }
        if touched {
            changed.push(room.id.clone());
        }
    }
    changed
}

fn normalize_harness(h: &mut Harness) -> bool {
    if return_to_tool(h) {
        return true;
    }
    let Some(kind) = HarnessKind::from_name(&h.kind) else {
        return false;
    };
    if !matches!(
        kind,
        HarnessKind::Claude | HarnessKind::Opencode | HarnessKind::Hermes
    ) {
        return false;
    }
    // `return_to_tool` declined for one of these kinds, so the record is not
    // in shell mode: a claim on it names a shell that is not running.
    let mut changed = h.shell_claim.take().is_some();
    if kind == HarnessKind::Opencode
        && let Some(cleaned) = h.cmd.as_deref().and_then(strip_legacy_opencode_args)
    {
        h.cmd = Some(cleaned);
        changed = true;
    }
    changed
}

/// `cmd` without the arguments older builds stored for opencode: `--port <n>`,
/// `--port=<n>`, `--hostname <h>`, `--hostname=<h>` and `--continue` (the spawn
/// picks the port and the resume form itself now, #754). Everything else keeps
/// its order; the program (first element) is never touched. `None` when there
/// is nothing to strip, so applying it again changes nothing.
#[must_use]
pub fn strip_legacy_opencode_args(cmd: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(cmd.len());
    let mut args = cmd.iter().enumerate().peekable();
    while let Some((i, a)) = args.next() {
        if i > 0 {
            if a == "--continue" || a.starts_with("--port=") || a.starts_with("--hostname=") {
                continue;
            }
            if a == "--port" || a == "--hostname" {
                // The value goes too, unless there is none or it is a flag.
                let _ = args.next_if(|(_, v)| !v.starts_with('-'));
                continue;
            }
        }
        out.push(a.clone());
    }
    (out.len() != cmd.len()).then_some(out)
}
