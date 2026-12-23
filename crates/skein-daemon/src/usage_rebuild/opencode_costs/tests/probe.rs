//! Diagnostic probe (#1117), not a regression test: repairs a COPY of a real
//! database twice and prints counts only.
//!
//! Set `SKEIN_OPENCODE_COST_DB` to the copy and `SKEIN_OPENCODE_COST_STORE`
//! to an `opencode.db`, which is only read. The copy is written to.

#![allow(clippy::print_stdout)]

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, Row};

use super::super::{read_rows, repair};
use crate::db::Database;

/// Whether the path lies in the data folder of a Skein build.
fn in_app_data(path: &Path) -> bool {
    path.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("com.timeloop-vault.skein")
    })
}

/// Unrepaired v1 rows: all of them, and those without a time.
fn counts(db: &Database) -> (usize, usize) {
    let (wanted, _) = read_rows(db).unwrap();
    let undated = wanted.iter().filter(|r| r.timestamp_ms == 0).count();
    (wanted.len(), undated)
}

fn query<T>(path: &Path, sql: &str, map: fn(&Row<'_>) -> rusqlite::Result<T>) -> Vec<T> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = conn.prepare(sql).unwrap();
    stmt.query_map([], map)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// opencode (or unnamed) v1 cost rows that name no model, linked or not.
fn without_model(path: &Path) -> i64 {
    query(
        path,
        "SELECT COUNT(*) FROM harness_actions \
         WHERE kind = 'turn_cost' AND (harness_kind = 'opencode' OR harness_kind IS NULL) \
           AND json_valid(payload) AND json_type(payload, '$.snapshot') IS NOT NULL \
           AND json_extract(payload, '$.model') IS NULL",
        |r| r.get(0),
    )[0]
}

/// The JSON text of the four content keys of every cost row.
fn content(path: &Path) -> Vec<(i64, [Option<String>; 4])> {
    query(
        path,
        "SELECT id, payload -> '$.reason', payload -> '$.tokens', \
                payload -> '$.cost', payload -> '$.snapshot' \
         FROM harness_actions WHERE kind = 'turn_cost' AND json_valid(payload) ORDER BY id",
        |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])),
    )
}

#[test]
#[ignore = "diagnostic: set SKEIN_OPENCODE_COST_DB and SKEIN_OPENCODE_COST_STORE"]
fn opencode_cost_repair_probe() {
    let (Ok(db_path), Ok(store)) = (
        std::env::var("SKEIN_OPENCODE_COST_DB"),
        std::env::var("SKEIN_OPENCODE_COST_STORE"),
    ) else {
        println!("SKEIN_OPENCODE_COST_DB / _STORE not set; nothing to probe");
        return;
    };
    let db_path = PathBuf::from(db_path)
        .canonicalize()
        .expect("the database copy does not exist");
    assert!(
        !in_app_data(&db_path),
        "refusing a database in a Skein data folder: point the probe at a copy"
    );
    let store = PathBuf::from(store);

    let db = Database::open(&db_path).unwrap();
    let (total, undated) = counts(&db);
    println!("unsourced v1 cost rows: {total}, undated: {undated}");
    println!("rows without a model before: {}", without_model(&db_path));
    let before = content(&db_path);
    println!("first run: {:?}", repair(&db, Some(&store)).unwrap());
    let (left, undated_left) = counts(&db);
    println!("after: unsourced {left}, undated {undated_left}");
    println!("rows without a model after: {}", without_model(&db_path));
    let second = repair(&db, Some(&store)).unwrap();
    println!(
        "second run changes: linked {}, dated {}",
        second.linked, second.dated
    );
    let after = content(&db_path);
    assert_eq!(before.len(), after.len(), "the number of cost rows changed");
    let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert_eq!(
        changed, 0,
        "rows whose reason, tokens, cost or snapshot changed"
    );
    println!("content unchanged in all {} cost rows", after.len());
}

#[test]
fn the_probe_refuses_a_skein_data_folder() {
    assert!(in_app_data(Path::new(
        "/x/com.timeloop-vault.skein.dev/skein.db"
    )));
    assert!(!in_app_data(Path::new("/x/copy/skein.db")));
}
