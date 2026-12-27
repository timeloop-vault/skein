//! The caps on what one listing carries, for both ends of a link.

use serde::Serialize;

pub(crate) const MAX_ROWS: usize = 500;
/// Of the rows' own JSON, without the list around them.
pub(crate) const MAX_ROW_BYTES: usize = 1024 * 1024;
/// Of the path `findRoomsForPath` asks about.
pub(crate) const MAX_PATH_BYTES: usize = 4096;

/// The leading rows that fit both caps, and whether any were dropped. Stops
/// at the first row that does not fit, so no later row overtakes it.
pub(crate) fn cap_rows<T: Serialize>(mut rows: Vec<T>) -> (Vec<T>, bool) {
    let mut bytes = 0;
    let fit = rows
        .iter()
        .take(MAX_ROWS)
        .take_while(|row| {
            // A row that cannot be serialized cannot be sent either.
            bytes += serde_json::to_vec(row).map_or(MAX_ROW_BYTES + 1, |json| json.len());
            bytes <= MAX_ROW_BYTES
        })
        .count();
    let dropped = fit < rows.len();
    rows.truncate(fit);
    (rows, dropped)
}
