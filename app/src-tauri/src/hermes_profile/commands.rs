//! Tauri commands for Hermes profiles (#626/#627): list them with the
//! state of Skein's MCP entry, preview the edit, and make it with the
//! user's consent. Forwarders to the daemon's dispatcher (#794); the DTOs
//! and the listing/preview/inject logic live in
//! `skein_daemon::hermes_profile::entries`, run by `dispatch/hermes_profile.rs`.

use skein_proto::Request;
use skein_proto::request::HermesProfileRequest;

use crate::commands::link::{Link, call_json};

fn hermes(request: HermesProfileRequest) -> Request {
    Request::HermesProfile(request)
}

/// Hermes profiles and the state of Skein's MCP entry in each.
#[tauri::command]
pub async fn hermes_list_profiles(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, hermes(HermesProfileRequest::ListProfiles)).await
}

/// What adding Skein's entry to `profile` would insert.
#[tauri::command]
pub async fn hermes_profile_entry_preview(
    profile: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        hermes(HermesProfileRequest::EntryPreview { profile }),
    )
    .await
}

#[tauri::command]
pub async fn hermes_profile_inject(
    profile: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, hermes(HermesProfileRequest::Inject { profile })).await
}
