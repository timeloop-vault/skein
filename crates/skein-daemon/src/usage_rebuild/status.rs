//! The per-harness outcome, saved after every transcript has been read.

use std::collections::HashSet;

use super::harnesses::Candidate;
use crate::db::{Database, UsageReader, UsageRebuildHarnessRow, UsageRebuildStatus};

/// What the pass saw of one harness's transcripts.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Seen {
    /// At least one transcript belongs to it.
    pub found: bool,
    pub unreadable: bool,
    /// A response of its transcripts is recorded for another harness, or left
    /// to the live tail.
    pub covered: bool,
}

/// Save every harness's outcome and return how many are incomplete.
///
/// `incomplete`, not the status, is what a report counts: a harness whose
/// transcript is gone but whose usage is all recorded is `TranscriptMissing`
/// and complete.
pub(super) fn save(
    db: &Database,
    reader: &UsageReader,
    harnesses: &[Candidate],
    seen: &[Seen],
    deferred: &HashSet<String>,
    now_ms: i64,
    room_alive: &dyn Fn(&str) -> bool,
) -> Result<usize, String> {
    // Read afresh: this sees the pass's own rows and the live tail's.
    let mut recorded = HashSet::new();
    for h in harnesses {
        recorded.extend(reader.usage_requests(&h.id)?);
    }
    let mut incomplete_count = 0;
    for (h, seen) in harnesses.iter().zip(seen) {
        if !room_alive(&h.room_id) {
            continue;
        }
        let turns: HashSet<String> = match h.start_ms {
            Some(start) => reader.turn_requests(&h.id, start)?.into_iter().collect(),
            None => HashSet::new(),
        };
        let missing = turns
            .iter()
            .filter(|r| !recorded.contains(*r) && !deferred.contains(*r))
            .count();
        // An unreadable file may hide responses nothing else counts.
        // Once a transcript was found and read, an empty result means nothing
        // happened after the harness started, not a gap.
        let nothing_recorded = !seen.found
            && reader.usage_sources(&h.id)?.is_empty()
            && !seen.covered
            && !turns.iter().any(|r| recorded.contains(r))
            && reader.has_claude_work(&h.id)?;
        let incomplete = seen.unreadable || missing > 0 || nothing_recorded;
        let status = if seen.unreadable {
            UsageRebuildStatus::Unreadable
        } else if seen.found && missing == 0 {
            UsageRebuildStatus::Rebuilt
        } else if seen.found {
            UsageRebuildStatus::PartlyMissing
        } else if h.session_id.is_none() {
            UsageRebuildStatus::NoSessionId
        } else {
            UsageRebuildStatus::TranscriptMissing
        };
        db.save_usage_rebuild_harness(&UsageRebuildHarnessRow {
            harness_id: h.id.clone(),
            room_id: h.room_id.clone(),
            status,
            missing_turns: u32::try_from(missing).unwrap_or(u32::MAX),
            incomplete,
            checked_ms: now_ms,
        })?;
        incomplete_count += usize::from(incomplete);
    }
    Ok(incomplete_count)
}
