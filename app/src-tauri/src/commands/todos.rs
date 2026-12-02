//! The global manual todo list (#335): boot-time load and wholesale save.
//! Forwarders to the daemon's dispatcher (#794); the logic, including the
//! save sequence, is in `skein-daemon`'s `dispatch/todos.rs`.

use serde_json::Value;
use skein_proto::Request;
use skein_proto::request::TodosRequest;

use super::link::{Link, call_json};

/// Every stored todo, in saved order, as the opaque JSON the frontend
/// wrote. Unparseable rows are skipped with a warning.
#[tauri::command]
pub(crate) async fn db_load_global_todos(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Todos(TodosRequest::Load)).await
}

/// Replaces the stored list wholesale. An empty list is a legitimate
/// save, unlike rooms: the frontend only saves after a successful load.
#[tauri::command]
pub(crate) async fn db_save_global_todos(
    todos: Vec<Value>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Todos(TodosRequest::Save { todos })).await
}
