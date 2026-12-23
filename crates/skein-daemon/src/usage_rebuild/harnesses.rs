//! Which harnesses the pass covers, with what the database already knows
//! about each.

use std::collections::HashSet;

use crate::db::{Room, UsageReader};

const CLAUDE: &str = "claude";

/// One harness that can own transcript responses.
pub(super) struct Candidate {
    pub id: String,
    pub room_id: String,
    /// The session the record names; `None` also when there is no record.
    pub session_id: Option<String>,
    /// When Skein began recording it; `None` means it gets nothing.
    pub start_ms: Option<i64>,
}

/// Every Claude harness of every stored room, plus the ids with Claude work
/// that are in no record any more (closed harnesses) but whose room is stored.
/// Sorted by id.
pub(super) fn collect(rooms: &[Room], reader: &UsageReader) -> Result<Vec<Candidate>, String> {
    let mut out = Vec::new();
    let mut recorded = HashSet::new();
    for room in rooms {
        for h in &room.harnesses {
            recorded.insert(h.id.as_str());
            if h.kind == CLAUDE {
                out.push(Candidate {
                    id: h.id.clone(),
                    room_id: room.id.clone(),
                    session_id: h.session_id.clone().filter(|s| !s.is_empty()),
                    start_ms: reader.start_ms(&h.id)?,
                });
            }
        }
    }
    let stored: HashSet<&str> = rooms.iter().map(|r| r.id.as_str()).collect();
    for (id, room_id) in reader.harness_ids()? {
        if recorded.contains(id.as_str())
            || !stored.contains(room_id.as_str())
            || !reader.has_claude_work(&id)?
        {
            continue;
        }
        out.push(Candidate {
            start_ms: reader.start_ms(&id)?,
            id,
            room_id,
            session_id: None,
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}
