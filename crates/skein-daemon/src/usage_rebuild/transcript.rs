//! Reads one transcript file into whole API responses.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::time::UNIX_EPOCH;

use skein_harness::claude::{AssistantRow, ResponseFold, Row, parse_row};

/// How long a file must have been quiet before its last response is taken as
/// finished. A younger one may still be streaming, and a partial row would
/// block the live tail's final one.
pub(crate) const SETTLED_MS: i64 = 10 * 60 * 1000;

#[derive(Default)]
pub(crate) struct Transcript {
    /// `uuid` of every assistant row read.
    pub uuids: Vec<String>,
    /// The closed responses.
    pub responses: Vec<AssistantRow>,
    /// The last response of a recently written file, left to the live tail.
    pub deferred: Option<AssistantRow>,
}

/// Read a transcript. A line that is not UTF-8 or not a row is skipped; a
/// read error is returned, so a file cut short by one never counts as whole.
/// `main` skips sidechain rows, as the live tail does for
/// a session's own file; a subagent file is made of them.
pub(crate) fn read(path: &Path, main: bool, now_ms: i64) -> io::Result<Transcript> {
    // Before reading: a write during the read must not make the file look old.
    let settled = is_settled(path, now_ms);
    parse(BufReader::new(File::open(path)?), main, settled)
}

/// [`read`] over any reader.
pub(super) fn parse(reader: impl BufRead, main: bool, settled: bool) -> io::Result<Transcript> {
    let mut out = Transcript::default();
    let mut fold = ResponseFold::default();
    for line in reader.split(b'\n') {
        let line = line?;
        let Some(row) = std::str::from_utf8(&line).ok().and_then(parse_row) else {
            continue;
        };
        let sidechain = match &row {
            Row::Assistant(a) => a.is_sidechain,
            Row::User(u) => u.is_sidechain,
            _ => false,
        };
        if main && sidechain {
            continue;
        }
        if let Row::Assistant(a) = &row
            && let Some(uuid) = &a.uuid
        {
            out.uuids.push(uuid.clone());
        }
        out.responses.extend(fold.push(&row));
    }
    let last = fold.finish();
    if settled {
        out.responses.extend(last);
    } else {
        out.deferred = last;
    }
    Ok(out)
}

/// Whether the file has been quiet for [`SETTLED_MS`]. False when unreadable.
pub(crate) fn is_settled(path: &Path, now_ms: i64) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .is_some_and(|mtime| now_ms.saturating_sub(mtime) >= SETTLED_MS)
}
