//! The Files overlay's filesystem commands (#7, #49, #185, #409). Forwarders
//! to the daemon's dispatcher (#794); the logic, room scoping, DTOs and the
//! blocking pool (#171) are in `skein-daemon`'s `fs.rs` and `dispatch/fs.rs`.

use skein_proto::Request;
use skein_proto::request::FsRequest;

use super::link::{DaemonArg, call_bytes, call_json};

/// One-level directory listing. Hidden entries (`.foo`) are included —
/// the frontend filters by default but can opt-in. Common build /
/// dependency dirs are *not* skipped here either; that's a UX call,
/// not a filesystem call.
#[tauri::command]
pub async fn list_dir(path: String, daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Fs(FsRequest::ListDir { path })).await
}

/// Read up to `TEXT_MAX_BYTES` of `path` as text. Returns
/// `Err("binary")` when the leading sniff window contains a NUL byte.
#[tauri::command]
pub async fn read_file_text(path: String, daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Fs(FsRequest::ReadFileText { path })).await
}

/// Read `path`'s raw bytes for the Files editor / review pane image
/// preview (#409). Returns a [`tauri::ipc::Response`] — a raw
/// `ArrayBuffer` on the JS side, not JSON — because #46 found base64
/// breaks down on large images.
///
/// Same room scope as the other commands. Refuses a path that is not
/// one of `skein_review::is_image_path`'s known extensions
/// (`Err("notimage")`) and a file over
/// `skein_review::MAX_IMAGE_BYTES` (`Err("toolarge:<len>")`).
#[tauri::command]
pub async fn read_image_bytes(
    path: String,
    daemon: DaemonArg,
) -> Result<tauri::ipc::Response, String> {
    call_bytes(&daemon, Request::Fs(FsRequest::ReadImageBytes { path })).await
}

/// `Some(rel)` when `path` is an existing regular file inside `root` (`rel`
/// is `/`-joined, relative to `root`), else null (#991). Asked of the daemon
/// that owns `root`, local or remote; the check is its `fs/terminal_paths.rs`.
#[tauri::command]
pub async fn files_path_in_room(
    root: String,
    path: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Fs(FsRequest::PathInRoom { root, path })).await
}

/// Write `content` to `path` — the Files editor's save (#185). Same
/// room scope as the reads. `expected_mtime_ms` is the staleness token
/// from `read_file_text` (or a previous save): the write is refused if
/// the file changed on disk since. Returns the new mtime. The temp-file
/// rename and `WRITE_LOCK` are in the daemon's `write_file_text_impl`.
#[tauri::command]
pub async fn write_file_text(
    path: String,
    content: String,
    expected_mtime_ms: i64,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let request = FsRequest::WriteFileText {
        path,
        content,
        expected_mtime_ms,
    };
    call_json(&daemon, Request::Fs(request)).await
}
