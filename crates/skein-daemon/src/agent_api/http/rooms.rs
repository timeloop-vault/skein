//! The room routes: open, close, find, list and read rooms.

use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use super::super::groups::ToolGroup;
use super::super::state::AgentApiState;
use super::super::verbs::{
    self, CloseRoomArgs, CreateRoomArgs, FindRoomsForPathArgs, GetRoomArgs, ListRoomsArgs,
};
use super::{authenticate, error_body, json_of, mail_context, refuse};

/// `POST /api/rooms` — the plain-JSON mirror of the MCP `create_room`
/// tool (#330). Takes `CreateRoomArgs` directly as the request body: it
/// already carries the camelCase wire shape the tool's own
/// `arguments` object does, so there is no separate body struct to keep
/// in sync the way `SendMessageBody` mirrors `SendMessageArgs`.
pub(super) async fn api_create_room(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    axum::Json(args): axum::Json<CreateRoomArgs>,
) -> Response {
    let caller = match authenticate(&state, &headers) {
        Ok(c) => c,
        Err(e) => return refuse(&e),
    };
    let mail = mail_context(&state);
    let room_creation_enabled = state.tool_groups().allows(ToolGroup::Rooms);
    match verbs::create_room(&state, &caller, &args, &mail, room_creation_enabled).await {
        Ok(v) => match json_of(v) {
            Ok(json) => (StatusCode::OK, axum::Json(json)).into_response(),
            Err(e) => error_body(StatusCode::INTERNAL_SERVER_ERROR, e.message()),
        },
        Err(e) => error_body(
            StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            e.message(),
        ),
    }
}

/// `POST /api/rooms/{room_id}/close` — the plain-JSON mirror of the MCP
/// `close_room` tool (#411). `room_id` comes from the path, exactly like
/// `api_get_room`; unlike that route this one is scoped to the caller's
/// own room the normal way — `close_room` requires the caller to be the
/// TARGET's creator, so there is no cross-room read to protect here the
/// way `find_rooms_for_path`/`get_room`/`list_harnesses` need to.
pub(super) async fn api_close_room(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    Path(room_id): Path<String>,
) -> Response {
    let caller = match authenticate(&state, &headers) {
        Ok(c) => c,
        Err(e) => return refuse(&e),
    };
    let closing_enabled = state.tool_groups().allows(ToolGroup::Rooms);
    let out = verbs::close_room(
        &state,
        &caller,
        &CloseRoomArgs { room: room_id },
        closing_enabled,
    )
    .await;
    match out.and_then(json_of) {
        Ok(json) => (StatusCode::OK, axum::Json(json)).into_response(),
        Err(e) => error_body(
            StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            e.message(),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FindRoomsQuery {
    path: Option<String>,
    daemon: Option<String>,
}

/// `GET /api/rooms/find?path=<p>&daemon=<id>` — the plain-JSON mirror of the MCP
/// `find_rooms_for_path` tool (#354). Unlike every route above it, the
/// verb underneath is not scoped to the caller's own room — see the
/// doc comment on `verbs::find_rooms_for_path` for why — so
/// authentication is all the token is used for.
pub(super) async fn api_find_rooms_for_path(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    query: Result<Query<FindRoomsQuery>, QueryRejection>,
) -> Response {
    if let Err(e) = authenticate(&state, &headers) {
        return refuse(&e);
    }
    let q = match query {
        Ok(Query(q)) => q,
        Err(e) => return error_body(e.status(), &e.body_text()),
    };
    let args = FindRoomsForPathArgs {
        path: q.path.unwrap_or_default(),
        daemon: q.daemon,
    };
    let out = verbs::find_rooms_for_path_routed(&state, &args).await;
    match out.and_then(json_of) {
        Ok(json) => (StatusCode::OK, axum::Json(json)).into_response(),
        Err(e) => error_body(
            StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            e.message(),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ListRoomsQuery {
    created_by: Option<String>,
    #[serde(default)]
    include_archived: bool,
    #[serde(default)]
    include_retired: bool,
    /// Comma-separated, e.g. `running,waiting`.
    lifecycle: Option<String>,
    limit: Option<u32>,
    since: Option<String>,
    fields: Option<String>,
}

/// `GET /api/rooms?created_by=me&include_archived=true&limit=..&since=..&lifecycle=running,waiting&fields=summary`
/// — the plain-JSON mirror of the MCP `list_rooms` tool (#356, #612).
/// Archived rooms are hidden unless `include_archived` (or
/// `include_retired`) is true. Async, unlike every synchronous route
/// above that goes through `with_caller`, because the verb underneath is.
pub(super) async fn api_list_rooms(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    Query(q): Query<ListRoomsQuery>,
) -> Response {
    let caller = match authenticate(&state, &headers) {
        Ok(c) => c,
        Err(e) => return refuse(&e),
    };
    let mail = mail_context(&state);
    let out = verbs::list_rooms(
        &state,
        &caller,
        &ListRoomsArgs {
            created_by: q.created_by,
            include_archived: q.include_archived,
            include_retired: q.include_retired,
            lifecycle: q.lifecycle.map(|l| {
                l.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }),
            limit: q.limit,
            since: q.since,
            fields: q.fields,
        },
        &mail,
    )
    .await;
    match out.and_then(json_of) {
        Ok(json) => (StatusCode::OK, axum::Json(json)).into_response(),
        Err(e) => error_body(
            StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            e.message(),
        ),
    }
}

/// `GET /api/rooms/{room_id}` — the plain-JSON mirror of the MCP
/// `get_room` tool (#356). Not scoped to the caller's own room — see
/// the doc comment on `verbs::get_room` for why — so authentication
/// here is only "does this token exist at all", same as
/// `api_find_rooms_for_path`.
pub(super) async fn api_get_room(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    Path(room_id): Path<String>,
) -> Response {
    if let Err(e) = authenticate(&state, &headers) {
        return refuse(&e);
    }
    let out = verbs::get_room(&state, &GetRoomArgs { room: room_id }).await;
    match out.and_then(json_of) {
        Ok(json) => (StatusCode::OK, axum::Json(json)).into_response(),
        Err(e) => error_body(
            StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            e.message(),
        ),
    }
}
