# crates/skein-daemon

The Tauri-free server side of Skein (#580): rooms, PTYs, harness phase, review, the
agent API and the socket server. `skeind` runs it; the app reaches it over a socket
(#800). The frontend is never an authority here.

## Modules (`src/`)

Folders with their own CLAUDE.md hold the rules for that area.

- `daemon.rs`: `Daemon::build` wires every piece; `start_rooms`, delivery hooks.
- `room_store/`: authoritative room records, commands, persistence; `rooms_load.rs`.
- `room_gate/`: the verdict on a room's folder (missing, other repo).
- `harness_runner/`: starts, stops and reconciles harness processes.
- `pty/`: PTY threads, terminal engine, frames, process tree.
- `transport/`: socket server, network (TLS) listener, streams, events.
- `dispatch/`: request to handler; what a remote or peer origin may do.
- `client_router/`: which client answers a daemon call (see `transport/`).
- `devices/`, `peer_link/`, `tls_identity/`: pairing, tokens, daemon links.
- `peer_ids.rs`, `peer_mail/`: qualified ids; mail between linked daemons. Outbox rows
  are inserted, lanes started and rows ended unsent (expired, unlinked) only by
  `peer_mail/router/`'s coordinator task. Queued mail ends when the daemon is linked in
  neither direction, not when one link goes. Notice text is our own words, never a peer's.
- `accept/`: the "accept connections" setting (#1208): `accept.json`, the data folder
  check (Windows), and `AcceptService`, the only opener and closer of the network listener (`--listen` too). Its
  link holds the dispatcher, which holds it, so only its `shutdown` frees both. While a
  listener is wanted its status never turns `off` (a refusal aside): clients announce
  every off-to-on as a turn-on (#1210).
- `prompt_delivery/`: the one writer of prompts and nudges into a harness.
- `workspaces/`: the optional workspace root and folder listing (#981).
- `harness_phase/`: the phase machine; the daemon is the only phase authority.
- `harness_events_*`, `harness_actions_*`, `harness_work_hermes*`, `usage_rebuild/`,
  `db/`: tool telemetry, action rows, usage and sqlite.
- `agent_api/`, `review*`, `structured/` + `acp/`, `harness_argv/`, `harness_config*`,
  `plan_usage*`: each with its own rules.
- `design/`, `fs/`, `git.rs`, `spawn_env/`, `spawn_settings/`: preview serving, file
  access, thin DTOs over `skein-git`, spawn environment.
- `event_seq.rs`, `lifecycle.rs`, `instance_lock.rs`, `daemon_id.rs`: event numbering,
  stop sequence, one daemon per data dir, persistent daemon id.
- `owner_only_file.rs`, `log_filter.rs`: secrets on disk, what no log may hold.
- `watcher.rs`: worktree and HEAD watchers.

## Crate-wide rules

- This crate never depends on `tauri` (`cargo tree -p skein-daemon` lists none) and
  must not be linked by `skein-client` or `skein-tray`.
- `app/src-tauri` re-exports only a few modules at their old paths (`lib.rs`: `db`,
  `event_sink`, `git`, `harness_kind`, `pty`, `room_paths`, `stream_sink`; and
  `agent_api::*`). The `test-support` feature exposes `db::test_support` to its tests only.
- `unsafe_code = "forbid"`. The crate has its own `[lints]` table only to also allow
  `missing_errors_doc` / `missing_panics_doc` (app code moved as is).
- **Persisted records:** a new `Room` / `Harness` field MUST be `#[serde(default)]` or
  `Option` (#167); read `src/room_store/CLAUDE.md`, "Adding a field", first.
- **Commands:** a new request group or variant needs `dispatch/` arms, `yields`, a
  remote-scope claim and peer-scope placement (`src/dispatch/`). The wire form is
  golden-tested; changing it bumps `PROTO_VERSION` (see `skein-proto`).
- **Git:** Skein performs no git mutations. Tests build fixture repos with `git2`,
  never by spawning `git` (hooks export `GIT_DIR`).
- **Tauri is not the only client:** there may be no client, one, or several (remote
  devices, tray, peer daemons). Nothing may wait for a webview to make progress.
- Events go out through the sink wrapped once by `SeqEventSink` (`event_seq.rs`,
  #757): one per-daemon `seq` in every payload, bounded replay log. Clients use `seq` to
  drop what a load or snapshot already covers (rooms: at or below the load's seq; phase:
  not newer than the last for that harness); rooms events after the load apply in arrival
  order (`docs/skeind-event-sink.md`, "Event seq and replay").

## Rules that sit in another folder

A file `foo.rs` beside a `foo/` folder does not load `foo/CLAUDE.md`, and some areas have
their rules elsewhere. Read the file named here first.

| Code in `src/` | Read |
| --- | --- |
| `agent_api.rs` (refused-by-name list, token scope) | `src/agent_api/CLAUDE.md` |
| `harness_config.rs`, `plan_usage.rs`, `plan_usage/` | `src/harness_config/CLAUDE.md` |
| `harness_events_claude.rs` | `src/harness_events_claude/CLAUDE.md` |
| `review.rs` (baselines) | `src/review/CLAUDE.md` |
| `review_surface.rs` (anchoring, sign-off) | `src/review_surface/CLAUDE.md` |
| `harness_actions_*` | `src/harness_events_claude/`, `src/review/` (baseline capture), `src/usage_rebuild/` (cost rows) |
| `harness_events_opencode*`, `harness_work_hermes*` | `src/harness_phase/CLAUDE.md` |
| `acp/` | `src/structured/CLAUDE.md` |
| `client_router/` | `src/transport/CLAUDE.md` |
| `peer_link/`, `tls_identity/`, `owner_only_file.rs`, `log_filter.rs` | `src/devices/CLAUDE.md` |
| `workspaces/`, `fs/terminal_paths.rs` | `src/dispatch/CLAUDE.md`, "Files for remote clients" |
| `rooms_load.rs` | `src/room_store/CLAUDE.md`, "Loading" |
| `resume.rs` (session-existence probes) | `src/harness_argv/CLAUDE.md` |

## Spawn environment, files and agents

- `spawn_env`: PATH/env merge for harness PTYs (#72, #192, #197, #207): login-shell probe,
  stripping of the host terminal's identity, PATHEXT resolution before portable-pty (which
  gets a resolved program). `spawn_settings`: the user's persisted overrides.
- `room_paths`: the one path-to-room matcher, shared by open-from-outside and
  `find_rooms_for_path` (#354). String-only: callers that can touch disk canonicalize first.
- `fs.rs`: list, read and write are scoped to the rooms: `ensure_room_scope` canonicalizes
  and requires a room cwd as prefix (#174). `write_file_text` returns an mtime token for
  staleness (#185).
- `agents.rs`: over skein-harness's agent discovery (#246) it resolves the program the way a
  real spawn does and passes the injected `--plugin-dir` (#215), so the list matches what the
  spawn will accept.
- `git.rs` is a thin DTO layer. Anything richer than DTO glue belongs in `crates/skein-git`,
  where it is testable.
- Per-kind default agent (#248): `defaultAgents` in `settings.json`
  (`SpawnSettings.default_agents`, `None` = never imported). A whole-settings save never
  changes it; only `default_agents_import` (once, non-overwriting, from the webview's legacy
  localStorage map) and `default_agent_set` write it, and both refuse while `settings.json`
  is unreadable. No default is an absent key, never a name.
- Model label (#342): read from `turn_cost` rows and never written to the record
  (`Harness.model` is a placeholder). Claude: the newest row naming a model, skipping
  `<synthetic>` (main transcript only). opencode: the newest row of the current session, no
  label if it names no model. It travels as optional `model`/`modelShort` on
  `db_harness_context_sizes` (no PROTO_VERSION change), so a harness with no context size has
  no label.

## Harness telemetry (epic #50, #80)

- Sources: Claude = transcript tail (`src/harness_events_claude/`); opencode = Skein pins
  `--port` and subscribes to the embedded server's `/event` SSE stream; Hermes = hooks, the
  disk work poller and its rendered screen.
- Each source feeds two consumers: semantic events to the phase sinks (`src/harness_phase/`),
  and actions to `harness_actions` rows plus a `harness-action` event for live rows only.
- Cost history: `src/usage_rebuild/`; the roll-up: `src/db/CLAUDE.md`, "Telemetry roll-up".

## Start and stop

- `skeind.lock` in the data dir is taken before sqlite opens (#798): two daemons on
  one `skein.db` overwrite each other's rooms and revoke each other's tokens. Only
  `skeind` takes it (#800). The holder's pid is in `skeind.pid` (Windows cannot read
  a locked file).
- `daemon_id.rs` (#976): a UUID in `<data_dir>/daemon-id`, stable across restarts
  (the hello's `instanceId` is per run). A garbage file fails startup.
- A clean stop (`Daemon::shutdown`, #798) kills processes and writes no record, so
  the next start resumes the same harnesses.

## Watchers

- `watcher.rs`: 200 ms debounce; `.git/` is deliberately not filtered (index and refs
  are wanted). A linked worktree's HEAD and index live outside the folder, so its
  own admin dir is watched too, never the shared common dir (#563).
- The HEAD-only watch (#595) is the cheap one for the status-bar branch.

## Design docs

`docs/skeind-crates.md` (crate split), `skeind-p2-design.md` (daemon owns the
lifecycle), `skeind-p2b-design.md` (detached daemon, socket),
`skeind-terminal-design.md`, `skeind-p3-design.md` (remote), `skeind-p3b-design.md`
(daemon links), `agent-api.md`, `structured-mode.md`.
