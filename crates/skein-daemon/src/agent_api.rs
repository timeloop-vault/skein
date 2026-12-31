//! The agent-facing review API (#213, epic #52 D8).
//!
//! #211 gave the diff a lifetime and #212 gave the user somewhere to
//! write comments; the loop still closed by copy-paste. This module is
//! the half that closes it properly: a localhost HTTP server inside the
//! running Skein process, exposed as an MCP endpoint, so an agent in a
//! room can read the comments on its own work and answer them.
//!
//! # Why HTTP, inside the app
//!
//! Skein is a long-running desktop app. A stdio MCP server would be a
//! fresh process per harness with no route back to the instance holding
//! the database, so D8 chose localhost HTTP — and both harnesses speak
//! MCP over HTTP with custom headers (Claude Code `type: "http"`,
//! opencode `type: "remote"`), which is why there is no separate bridge
//! binary here. One endpoint, both clients, nothing extra to ship.
//!
//! # The token is the scope
//!
//! No request carries a room id. Authentication resolves a bearer token
//! to exactly one room, and every verb is scoped to that room — so a
//! harness cannot read, answer or address another room's review even by
//! guessing an id. `X-Skein-Harness` adds *attribution* on top of that,
//! and is never trusted for authorisation.
//!
//! # Resolve is not here, and that is the point
//!
//! The agent gets read, [`verbs::reply`] and [`verbs::mark_addressed`].
//! It cannot resolve a thread: an agent that can close its own comments
//! removes the gate the review loop exists to provide, and the user
//! would find "resolved" threads they never read. `tools/list` does not
//! offer it and `tools/call` refuses it by name.
//!
//! # Where things are
//!
//! | module | question it answers |
//! | :-- | :-- |
//! | [`state`] | what does a handler have access to |
//! | [`auth`] | who is calling, and may they |
//! | [`verbs`] | what can they actually do |
//! | [`mcp`] | how does that look as MCP |
//! | [`http`] | the routes, and nothing else |
//! | `commands` (in `app/src-tauri`) | the Tauri boundary, for the settings readout |

pub mod auth;
pub mod client;
mod client_ask;
pub mod daemon_handles;
mod element;
mod element_source;
pub use crate::tool_groups as groups;
pub mod hermes_event;
pub mod http;
pub mod links;
pub mod mcp;
pub mod phase_tap;
mod render;
pub mod state;
pub mod token_lifecycle;
pub mod verbs;

#[cfg(test)]
mod client_ask_tests;
#[cfg(test)]
mod client_attached_tests;
#[cfg(test)]
mod close_harness_tests;
#[cfg(test)]
mod close_room_tests;
#[cfg(test)]
mod context_status_tests;
#[cfg(test)]
mod create_room_ceiling_tests;
#[cfg(test)]
mod create_room_spawn_tests;
#[cfg(test)]
mod create_room_stored_tests;
#[cfg(test)]
mod create_room_tests;
#[cfg(test)]
mod design_changes_tests;
#[cfg(test)]
mod design_invoke_tests;
#[cfg(test)]
mod design_screenshot_tests;
#[cfg(test)]
mod design_tests;
#[cfg(test)]
mod element_tests;
#[cfg(test)]
mod find_rooms_tests;
#[cfg(test)]
mod frontend_request_tests;
#[cfg(test)]
mod hermes_hook_route_tests;
#[cfg(test)]
mod hook_route_tests;
#[cfg(test)]
mod http_route_tests;
#[cfg(test)]
mod info_tests;
#[cfg(test)]
mod list_rooms_paging_tests;
#[cfg(test)]
mod mail_history_tests;
#[cfg(test)]
mod mail_notice_tests;
#[cfg(test)]
mod mail_outbox_history_tests;
#[cfg(test)]
mod mail_peer_tests;
#[cfg(test)]
mod mail_route_tests;
#[cfg(test)]
mod mail_send_tests;
#[cfg(test)]
mod mcp_protocol_tests;
#[cfg(test)]
mod open_harness_spawn_tests;
#[cfg(test)]
mod open_harness_tests;
#[cfg(test)]
mod plan_usage_route_tests;
#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod room_links_tests;
#[cfg(test)]
mod room_listing_tests;
#[cfg(test)]
mod signoff_required_tests;
#[cfg(test)]
mod structured_hook_tests;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod token_tests;
#[cfg(test)]
mod tool_groups_tests;
#[cfg(test)]
mod verb_atomicity_tests;

pub use state::AgentApiState;
