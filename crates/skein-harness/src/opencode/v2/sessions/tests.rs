//! Synthetic rows only.

use rusqlite::{Connection, params};

use super::*;

fn db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, parent_id TEXT, \
         directory TEXT NOT NULL, agent TEXT, time_created INTEGER NOT NULL, \
         time_updated INTEGER NOT NULL, time_archived INTEGER);",
    )
    .unwrap();
    conn
}

fn put(
    conn: &Connection,
    id: &str,
    parent: Option<&str>,
    dir: &str,
    created: i64,
    archived: Option<i64>,
) {
    conn.execute(
        "INSERT INTO session_v2 (id, parent_id, directory, agent, time_created, time_updated, \
         time_archived) VALUES (?1, ?2, ?3, NULL, ?4, ?4 + 1, ?5)",
        params![id, parent, dir, created, archived],
    )
    .unwrap();
}

fn ids(conn: &Connection, dir: &str) -> Vec<String> {
    root_sessions_for_directory(conn, dir)
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect()
}

#[test]
fn roots_of_one_folder_newest_first() {
    let conn = db();
    put(&conn, "ses_old", None, "/w/proj", 10, None);
    put(&conn, "ses_new", None, "/w/proj", 20, None);
    put(&conn, "ses_child", Some("ses_new"), "/w/proj", 30, None);
    put(&conn, "ses_other", None, "/w/other", 40, None);
    put(&conn, "ses_prefix", None, "/w/pro", 50, None);
    put(&conn, "ses_longer", None, "/w/proj-2", 60, None);
    assert_eq!(ids(&conn, "/w/proj"), ["ses_new", "ses_old"]);
}

#[test]
fn equal_creation_times_order_by_id() {
    let conn = db();
    put(&conn, "ses_b", None, "/w/proj", 10, None);
    put(&conn, "ses_a", None, "/w/proj", 10, None);
    assert_eq!(ids(&conn, "/w/proj"), ["ses_a", "ses_b"]);
}

#[test]
fn archived_is_included_and_every_column_is_read() {
    let conn = db();
    put(&conn, "ses_a", None, "/w/proj", 10, Some(99));
    assert_eq!(
        root_sessions_for_directory(&conn, "/w/proj").unwrap(),
        [V2Session {
            id: "ses_a".into(),
            parent_id: None,
            directory: "/w/proj".into(),
            agent: None,
            time_created: 10,
            time_updated: 11,
            time_archived: Some(99),
        }]
    );
    conn.execute("UPDATE session_v2 SET agent = 'build'", [])
        .unwrap();
    let got = root_sessions_for_directory(&conn, "/w/proj").unwrap();
    assert_eq!(got[0].agent.as_deref(), Some("build"));
}

#[test]
fn missing_table_is_empty_not_an_error() {
    let conn = Connection::open_in_memory().unwrap();
    assert_eq!(
        root_sessions_for_directory(&conn, "/w/proj").unwrap(),
        Vec::new()
    );
}
