use super::FolderTrustRow;
use crate::db::Database;
use crate::db::test_support::fresh_db;

fn row(key: &str, at: i64) -> FolderTrustRow {
    FolderTrustRow {
        folder_key: key.into(),
        folder: format!("display {key}"),
        trusted_at_ms: at,
        origin: "local".into(),
    }
}

fn keys(list: &[&str]) -> Vec<String> {
    list.iter().map(|k| (*k).to_owned()).collect()
}

#[test]
fn insert_then_any_hits_and_misses() {
    let (_dir, db) = fresh_db();
    assert!(!db.folder_trust_any(&keys(&["/a"])).unwrap());
    db.folder_trust_insert(&row("/a", 1)).unwrap();
    assert!(db.folder_trust_any(&keys(&["/a"])).unwrap());
    assert!(db.folder_trust_any(&keys(&["/x", "/a"])).unwrap());
    assert!(!db.folder_trust_any(&keys(&["/x", "/y"])).unwrap());
    assert!(!db.folder_trust_any(&[]).unwrap());
}

#[test]
fn first_answer_wins() {
    let (_dir, db) = fresh_db();
    let first = row("/a", 1);
    db.folder_trust_insert(&first).unwrap();
    let mut second = row("/a", 2);
    second.folder = "other".into();
    second.origin = "remote".into();
    db.folder_trust_insert(&second).unwrap();
    assert_eq!(db.folder_trust_list().unwrap(), vec![first]);
}

#[test]
fn list_is_ordered_by_time_then_key() {
    let (_dir, db) = fresh_db();
    for r in [row("/c", 2), row("/b", 5), row("/a", 5), row("/d", 1)] {
        db.folder_trust_insert(&r).unwrap();
    }
    let order: Vec<String> = db
        .folder_trust_list()
        .unwrap()
        .into_iter()
        .map(|r| r.folder_key)
        .collect();
    assert_eq!(order, keys(&["/d", "/c", "/a", "/b"]));
}

#[test]
fn keys_match_exactly() {
    let (_dir, db) = fresh_db();
    db.folder_trust_insert(&row("/repo", 1)).unwrap();
    for other in ["/Repo", "/repo/", "/rep", "/rep_", "/re%"] {
        assert!(!db.folder_trust_any(&keys(&[other])).unwrap(), "{other}");
    }
    db.folder_trust_insert(&row("/Repo", 2)).unwrap();
    db.folder_trust_insert(&row("/repo/", 3)).unwrap();
    assert_eq!(db.folder_trust_list().unwrap().len(), 3);
}

#[test]
fn rows_survive_reopening_the_db() {
    let (dir, db) = fresh_db();
    db.folder_trust_insert(&row("/a", 1)).unwrap();
    drop(db);
    let db = Database::open(&dir.path().join("test.db")).unwrap();
    assert_eq!(db.folder_trust_list().unwrap(), vec![row("/a", 1)]);
}

#[test]
fn delete_removes_only_the_exact_key() {
    let (_dir, db) = fresh_db();
    db.folder_trust_insert(&row("/repo", 1)).unwrap();
    db.folder_trust_insert(&row("/Repo", 2)).unwrap();
    assert!(!db.folder_trust_delete("/rep%").unwrap());
    assert!(db.folder_trust_delete("/repo").unwrap());
    assert!(!db.folder_trust_delete("/repo").unwrap());
    assert_eq!(db.folder_trust_list().unwrap(), vec![row("/Repo", 2)]);
}
