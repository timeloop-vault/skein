//! The Tauri commands the frontend invokes, grouped by what they act on.
//! (Commands for larger subsystems live beside them: `git`, `fs`,
//! `review`, `review_surface::commands`, `agent_api::commands`, …)
//!
//! Registration stays one list in `lib.rs`: `generate_handler!` is one
//! proc-macro invocation producing one invoke handler, and
//! `Builder::invoke_handler` replaces rather than merges, so per-module
//! handler lists can't be composed — commands are grouped by module path
//! in the single list instead.
//!
//! Every daemon-bound command is a forwarder (#794): it builds a `Request`
//! and sends it over the managed `Link` (`link.rs`); the logic is in
//! `skein-daemon`'s `dispatch/`. The commands that stay in the app (open
//! request, OS notifications, CLI shim, updater proxy) pull their own state.
//!
//! # Where things are
//!
//! - `link` — the `Link` forwarders share: `call_json` / `send_ordered`.
//! - `app` — `ping` and `frontend_log` (#362).
//! - `daemon` — the connection to skeind (#800): state, status, stop, start
//!   and restart, over the managed `Supervisor`.
//! - `pty` — write / resize / opencode scan.
//! - `harness_runner` — ensure-running / stop / detach over the daemon's
//!   `HarnessRunner` (#731).
//! - `harness_events` — attach/detach for Claude's JSONL tail (#50 L2c-1)
//!   and opencode's SSE stream (L2c-2).
//! - `harness_log` — the `harness_events` and `harness_actions` tables:
//!   recent-rows queries.
//! - `harness_phase` — client-only inputs to the daemon's phase
//!   machine (#732).
//! - `plan_usage` — the Claude plan's rate-limit windows, read from the
//!   daemon (#900).
//! - `delivery` — the daemon's prompt and mail delivery (#733): manual
//!   send, deliver-now, the client's draft facts, the held-mail snapshot.
//! - `devices` — the devices paired with a daemon: list, revoke (#988).
//! - `fs` — the Files overlay's list / read / write commands (#185, #409).
//! - `hosts` — the remote hosts (#987): list, pair, enable, remove, retry.
//! - `git` — the git commands: repo inspection, worktrees, status, diff and
//!   the two watchers.
//! - `rooms` — `db_load_rooms` / `rooms_execute` / `rooms_list` / `rooms_flush`.
//! - `structured` — the structured (ACP) harness stream, permission
//!   dialogs and turn cancel (#937).
//! - `telemetry` — the usage roll-up: tokens and USD (#344).
//! - `todos` — `db_load_global_todos` / `db_save_global_todos` (#335).
//! - `spawn_env` — `SpawnEnvState`, the Settings environment commands,
//!   agent discovery, and the default shell / home / cwd lookups.

pub(crate) mod accept;
pub(crate) mod app;
pub(crate) mod daemon;
pub(crate) mod delivery;
pub(crate) mod devices;
pub(crate) mod fs;
pub(crate) mod git;
pub(crate) mod harness_argv;
pub(crate) mod harness_events;
pub(crate) mod harness_log;
pub(crate) mod harness_phase;
pub(crate) mod harness_runner;
pub(crate) mod hosts;
pub(crate) mod link;
pub(crate) mod peers;
pub(crate) mod plan_usage;
pub(crate) mod pty;
pub(crate) mod rooms;
pub(crate) mod spawn_env;
pub(crate) mod structured;
pub(crate) mod telemetry;
pub(crate) mod todos;
pub(crate) mod workspaces;
