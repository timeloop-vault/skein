//! Diagnostic probe (#343), not a regression test: runs the pass twice over a
//! COPY of a real database and prints aggregate numbers only.
//!
//! Set `SKEIN_USAGE_REBUILD_DB` to the copy and `SKEIN_USAGE_REBUILD_HOME` to
//! the home directory whose transcripts to read. The copy is written to.

#![allow(clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::super::pass::{Pace, rebuild};
use crate::db::Database;

fn api_usage_rows(db: &Path) -> i64 {
    rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM harness_actions WHERE kind = 'api_usage'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
#[ignore = "diagnostic: set SKEIN_USAGE_REBUILD_DB and SKEIN_USAGE_REBUILD_HOME"]
fn usage_rebuild_probe() {
    let (Ok(db_path), Ok(home)) = (
        std::env::var("SKEIN_USAGE_REBUILD_DB"),
        std::env::var("SKEIN_USAGE_REBUILD_HOME"),
    ) else {
        println!("SKEIN_USAGE_REBUILD_DB / _HOME not set; nothing to probe");
        return;
    };
    let (db_path, home) = (PathBuf::from(db_path), PathBuf::from(home));
    assert!(
        !db_path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("skein.db")),
        "refusing a file named skein.db: point the probe at a copy"
    );
    assert!(db_path.is_file(), "the database copy does not exist");

    let db = Database::open(&db_path).unwrap();
    let rooms = db.load_all().unwrap().rooms;
    let run = || {
        let pace = Pace {
            max_sleep: Duration::ZERO,
        };
        let started = Instant::now();
        let report = rebuild(&db, &rooms, &home, crate::review::now_ms(), pace, &|_| true).unwrap();
        (report, started.elapsed())
    };
    let before = api_usage_rows(&db_path);
    let (first, elapsed) = run();
    let after = api_usage_rows(&db_path);
    let (second, second_elapsed) = run();

    let mut statuses: BTreeMap<&str, usize> = BTreeMap::new();
    for row in db.usage_rebuild_harnesses().unwrap() {
        *statuses.entry(row.status.as_str()).or_default() += 1;
    }
    println!("report: {first:?}");
    println!("elapsed: {elapsed:?}");
    println!("rows per status: {statuses:?}");
    println!(
        "incomplete: {}",
        db.usage_history_incomplete_count().unwrap()
    );
    println!("api_usage rows: before {before}, after {after}");
    println!(
        "second run: {} rows written in {second_elapsed:?}",
        second.rows_written
    );
}
