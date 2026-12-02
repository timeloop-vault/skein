//! The review baseline (#211). The Tauri-free logic lives in
//! `skein_daemon::review` (#581); this module holds the
//! `#[tauri::command]` forwarders (#794).

pub mod commands;
