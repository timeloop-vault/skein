//! The Tauri boundary for the review baseline (#211, #221): four
//! forwarders to the daemon's dispatcher (#794). The logic, the
//! blocking-pool use and the discovery catch-up are in `skein-daemon`'s
//! `dispatch/review.rs` and `review.rs`.

use skein_proto::Request;
use skein_proto::request::ReviewRequest as R;

use crate::commands::link::{Link, call_json, now_json};

type Json = Result<serde_json::Value, String>;

/// Every file in the room with unreviewed changes.
#[tauri::command]
pub async fn review_pending(room_id: String, cwd: String, link: tauri::State<'_, Link>) -> Json {
    call_json(&link, Request::Review(R::Pending { room_id, cwd })).await
}

/// Advance the baseline. **Never writes to the working tree.**
///
/// `path` `None` accepts every pending file in the room; `hunks` empty
/// accepts the whole file. Returns how many files moved.
#[tauri::command]
pub async fn review_accept(
    room_id: String,
    cwd: String,
    path: Option<String>,
    hunks: serde_json::Value,
    content_hash: Option<String>,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::Accept {
        room_id,
        cwd,
        path,
        hunks,
        content_hash,
    };
    call_json(&link, Request::Review(r)).await
}

/// Put the working tree back to the baseline. **Never moves the
/// baseline.** `hunks` empty rejects the whole file.
///
/// There is deliberately no reject-all: it is a destructive verb and
/// wants to be chosen per file.
#[tauri::command]
pub async fn review_reject(
    room_id: String,
    cwd: String,
    path: String,
    hunks: serde_json::Value,
    content_hash: Option<String>,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::Reject {
        room_id,
        cwd,
        path,
        hunks,
        content_hash,
    };
    call_json(&link, Request::Review(r)).await
}

/// Start watching `cwd` for review discovery (#221). Also runs one catch-up
/// sweep immediately, off the async runtime. Stays a plain `fn`.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn review_discovery_start(room_id: String, cwd: String, link: tauri::State<'_, Link>) -> Json {
    now_json(
        &link,
        Request::Review(R::DiscoveryStart { room_id, cwd }),
        None,
    )
}
