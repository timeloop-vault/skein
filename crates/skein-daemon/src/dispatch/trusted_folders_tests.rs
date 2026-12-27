//! Dispatcher tests for `structured.trustedFolders` and `trustedFolderRemove`
//! (#1134), over the trust tests' fixture.

use std::path::Path;

use serde_json::Value;
use skein_proto::folder_trust::{TrustedFolder, TrustedFolders};
use skein_proto::request::StructuredRequest;
use skein_proto::{Reply, Request, Response};

use super::RequestContext;
use super::structured_trust_tests::{Fx, s};
use crate::db::FolderTrustRow;
use crate::paths::Paths;
use crate::structured::trust::key_of;

fn list() -> Request {
    Request::Structured(StructuredRequest::TrustedFolders)
}

fn remove(key: &str) -> Request {
    Request::Structured(StructuredRequest::TrustedFolderRemove { key: key.into() })
}

/// Stores a yes for `folder` and gives its key.
fn insert(fx: &Fx, folder: &str, at: i64, origin: &str) -> String {
    let key = key_of(Path::new(folder));
    fx.d.db
        .folder_trust_insert(&FolderTrustRow {
            folder_key: key.clone(),
            folder: folder.to_owned(),
            trusted_at_ms: at,
            origin: origin.to_owned(),
        })
        .unwrap();
    key
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn listed(r: Response) -> TrustedFolders {
    serde_json::from_value(json_of(r)).unwrap()
}

fn row(key: &str, folder: &str, at: i64, origin: &str) -> TrustedFolder {
    TrustedFolder {
        key: key.to_owned(),
        folder: folder.to_owned(),
        trusted_at_ms: at,
        origin: origin.to_owned(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_list_shows_every_row_and_hides_none() {
    let fx = Fx::with_root("ws");
    let inside = s(&fx.dir("ws/in"));
    let outside = s(&fx.dir("out"));
    let b = insert(&fx, &outside, 2, "remote");
    let a = insert(&fx, &inside, 1, "local");

    let found = listed(fx.local(list()).await);
    assert_eq!(
        found.folders,
        [row(&a, &inside, 1, "local"), row(&b, &outside, 2, "remote")]
    );
    assert_eq!(found.hidden, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_folder_is_cleaned_and_its_key_still_removes_the_row() {
    let fx = Fx::new();
    let stored = format!("{}/a\u{202e}b\nc", s(&fx.base));
    let key = insert(&fx, &stored, 1, "local");

    let found = listed(fx.local(list()).await);
    assert_eq!(found.folders.len(), 1);
    assert_eq!(found.folders[0].folder, format!("{}/ab c", s(&fx.base)));
    assert_eq!(found.folders[0].key, key);
    assert_eq!(fx.rows(), [(stored, "local".to_owned())]);

    json_of(fx.local(remove(&found.folders[0].key)).await);
    assert_eq!(fx.rows(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_remove_takes_only_that_row_and_only_once() {
    let fx = Fx::new();
    let gone = insert(&fx, &s(&fx.dir("gone")), 1, "local");
    let kept = s(&fx.dir("kept"));
    insert(&fx, &kept, 2, "remote");

    json_of(fx.local(remove(&gone)).await);
    assert_eq!(fx.rows(), [(kept, "remote".to_owned())]);

    let err = fx.local(remove(&gone)).await.unwrap_err();
    assert!(err.starts_with("unknown_folder: "), "{err}");
    assert_eq!(fx.rows().len(), 1);
}

/// The reply shows `shown`, counts the rest and carries no trace of them.
fn assert_remote_view(reply: Response, shown: &[&str], hidden: &[(&str, &str)]) {
    let value = json_of(reply);
    let text = value.to_string();
    let found: TrustedFolders = serde_json::from_value(value).unwrap();
    let folders: Vec<&str> = found.folders.iter().map(|f| f.folder.as_str()).collect();
    assert_eq!(folders, shown);
    assert_eq!(found.hidden as usize, hidden.len());
    for (folder, key) in hidden {
        // As it would be written inside a JSON string.
        for secret in [folder, key] {
            let quoted = serde_json::to_string(secret).unwrap();
            let inner = &quoted[1..quoted.len() - 1];
            assert!(!text.contains(inner), "{inner} in {text}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_list_shows_the_scope_and_only_counts_the_rest() {
    let fx = Fx::with_root("ws");
    let room = fx.dir("elsewhere/room");
    fx.seed(&room, None);
    let inside = s(&fx.dir("ws/in"));
    let in_room = s(&fx.dir("elsewhere/room/sub"));
    let outside = s(&fx.dir("private"));
    let dotted = format!("{}/ws/in/../../private-too", s(&fx.base));
    fx.dir("private-too");
    insert(&fx, &inside, 1, "local");
    let k_out = insert(&fx, &outside, 2, "local");
    insert(&fx, &in_room, 3, "remote");
    let k_dotted = insert(&fx, &dotted, 4, "local");

    assert_remote_view(
        fx.remote(list()).await,
        &[&inside, &in_room],
        &[(&outside, &k_out), (&dotted, &k_dotted)],
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_out_of_the_scope_is_hidden_from_a_remote() {
    let fx = Fx::with_root("ws");
    let target = fx.dir("private");
    let link = fx.base.join("ws/link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let link = s(&link);
    let key = insert(&fx, &link, 1, "local");

    assert_remote_view(fx.remote(list()).await, &[], &[(&link, &key)]);
    let err = fx.remote(remove(&key)).await.unwrap_err();
    assert!(err.starts_with("unknown_folder: "), "{err}");
    assert_eq!(fx.rows().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_root_and_no_rooms_a_remote_sees_nothing() {
    let fx = Fx::new();
    let a = s(&fx.dir("a"));
    let b = s(&fx.dir("b"));
    let ka = insert(&fx, &a, 1, "local");
    let kb = insert(&fx, &b, 2, "remote");

    assert_remote_view(fx.remote(list()).await, &[], &[(&a, &ka), (&b, &kb)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_removes_in_scope_only_and_cannot_probe_outside_it() {
    let fx = Fx::with_root("ws");
    let inside = insert(&fx, &s(&fx.dir("ws/in")), 1, "local");
    let outside_folder = s(&fx.dir("private"));
    let outside = insert(&fx, &outside_folder, 2, "local");

    let refused = fx.remote(remove(&outside)).await.unwrap_err();
    let absent = fx.remote(remove("no-such-key")).await.unwrap_err();
    assert!(refused.starts_with("unknown_folder: "), "{refused}");
    assert_eq!(refused, absent);
    assert_eq!(fx.rows().len(), 2);

    json_of(fx.remote(remove(&inside)).await);
    assert_eq!(fx.rows(), [(outside_folder, "local".to_owned())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_cannot_be_read_is_an_error_not_an_empty_list() {
    let fx = Fx::with_root("ws");
    let key = insert(&fx, &s(&fx.dir("ws/in")), 1, "local");
    let paths = Paths {
        data_dir: fx.base.join("data"),
        resource_dir: Err("no bundle in tests".to_owned()),
    };
    rusqlite::Connection::open(paths.db_path())
        .unwrap()
        .execute_batch("DROP TABLE folder_trust")
        .unwrap();

    for reply in [
        fx.local(list()).await,
        fx.remote(list()).await,
        fx.local(remove(&key)).await,
        fx.remote(remove(&key)).await,
    ] {
        let err = reply.unwrap_err();
        assert!(err.starts_with("store_failed: "), "{err}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_can_neither_list_nor_remove() {
    let fx = Fx::with_root("ws");
    let folder = s(&fx.dir("ws/in"));
    let key = insert(&fx, &folder, 1, "local");

    for request in [list(), remove(&key)] {
        let ctx = RequestContext::peer(Some(1), "peer1".to_owned(), Some("cred".to_owned()));
        let reply = fx.d.dispatch_with(ctx, request, None).await;
        assert_eq!(reply, Err("peer_scope".to_owned()));
    }
    assert_eq!(fx.rows(), [(folder, "local".to_owned())]);
}
