# Crates: the server side leaves the app (#580)

Phase 1d of the skeind extraction (epic #575, docs/skeind-recon.md, #580)
moved the Tauri-free leaf modules out of `app/src-tauri` into two new
workspace crates. Phase 1e part 1 (#581) moved the next layer: files, git,
the room load, perf, the design server and the review surface. Part 2 of
#581 moved the engines: the PTY manager and the harness event and action
adapters. #582 moved the last large piece, the agent API, and added the
in-process transport that lets the daemon talk back to the client. Behaviour
is unchanged: the app re-exports every moved module at its old path where it
still imports it, so no importer changed.

Since #800 the app is a socket client of the separate `skeind` process
(the `skeind` and `skein-tray` crates, and `skein-client`, are not drawn
here; see the section "After #800" below). Figure: crate layout at the end of phase 1 (#582), arrows pointing from a crate to
what it depends on, with what each of the two sides holds. Renders the
`[dependencies]` path entries of each `Cargo.toml` and the module lists
below; non-normative, the manifests and the text are authoritative.

```mermaid
flowchart TD
    subgraph OUT["Outside the workspace"]
        APP["app/src-tauri"]
        STAYS["Stays in the app: terminal_paths, build_info, daemon_conn, socket_link, socket_events, socket_calls, the tauri_event_sink/stream_sink/client seam impls, client-only files"]
        WRAP["Tauri wrappers: commands/*, resume, agent_api/commands, design/commands, review/commands, review_surface/commands, hermes_profile/commands, harness_actions_hermes"]
    end
    subgraph WS["Cargo workspace"]
        DAEMON["skein-daemon"]
        MOVED1["Moved in #580: db, spawn_env, spawn_settings, watcher, resume probes, seams"]
        MOVED2["Moved in #581 part 1: fs, git, rooms, perf_hist, perf_spans, design, review, review_surface"]
        MOVED3["Moved in #581 part 2: pty, harness_config, agents, harness_events, harness_actions, harness_work_hermes, hermes_profile, opencode_sidecar"]
        MOVED4["Moved in #582: agent_api, daemon, transport"]
        PROTO["skein-proto"]
        GIT["skein-git"]
        HARNESS["skein-harness"]
        REVIEW["skein-review"]
        PROCPRIO["skein-procprio"]
        SYSLOAD["skein-sysload"]
        WEBSHOT["skein-webshot"]
        WINNOTIFY["skein-winnotify"]
    end
    APP --> DAEMON
    APP --> GIT
    APP --> HARNESS
    APP --> REVIEW
    APP --> PROCPRIO
    APP --> SYSLOAD
    APP --> WEBSHOT
    APP --> WINNOTIFY
    DAEMON --> PROTO
    DAEMON --> HARNESS
    DAEMON --> GIT
    DAEMON --> REVIEW
    DAEMON --> PROCPRIO
    DAEMON --- MOVED1
    DAEMON --- MOVED2
    DAEMON --- MOVED3
    DAEMON --- MOVED4
    APP --- WRAP
    APP --- STAYS
```

## The two crates and the rule

- `crates/skein-proto` is wire types: plain data that skeind and its
  clients both need to name. serde (and serde_json) only, no logic. It has
  `PROTO_VERSION: u32 = 17` (the list below stops at 11; 12 to 17 are in crates/skein-proto/CLAUDE.md, "Protocol versions"; 1 until #796, 2 since #796, 3 since #798, 4 since #797, 5 since #800: the read-only `rooms` request `list`, 6 in #898, 7 since #900: the `planUsage` request group, 8 since #937: the `setHarnessFrontEnd` room command and the `structured` request group, 9 since #938: the `structured.attach` stream, 10 since #758: eight more room commands, `startShell` to `setActiveHarness`, 11 since #947: the `structured.setConfigOption` request), the `Room`/`Harness` family (`rooms`),
  `HarnessEvent`/`HarnessAction` (`harness_log`), `HarnessKind`
  (`harness_kind`), `PendingDto`/`TranscriptStatDto` (`resume`) and
  `DropReason` (`spawn_env`). Since #795 it also has `wire/`: the frame,
  the hello and its reply, the response envelope and the endpoint name
  (pure, no tokio; see skeind-p2b-design.md, "Slice 6 as built"). Since
  #796 it also has `streams.rs` (`PtyEvent`, `ClaudeEvent`,
  `OpencodeEvent`, `BackgroundKind`, `OutcomeStatus`) and `wire/stream.rs`
  (`StreamKind`, `Request::stream_kind`, `Subscribe`, `StreamItem`, the
  stream codecs). `skein-harness` now depends on skein-proto, for
  `BackgroundKind` and `OutcomeStatus`.
- `crates/skein-daemon` is the Tauri-free server side. `cargo tree -p
  skein-daemon` lists no tauri. It depends on skein-proto, skein-harness
  skein-git, skein-review and skein-procprio. Part 2 added portable-pty,
sysinfo, listeners, reqwest, rustls and futures-util.
  #793 added `alacritty_terminal = "=0.26.0"`, the terminal engine in
  `pty/engine` (see skeind-terminal-design.md). It brings PTY and
  event-loop crates this code never uses (polling, piper, miow,
  signal-hook, rustix-openpty) and has no feature gate to switch them off.

The rule: a type that crosses the wire and carries no behaviour goes in
skein-proto. Code that runs on the server and needs no Tauri goes in
skein-daemon. Anything that touches `tauri::*` stays in the app.

## What moved into skein-daemon

`db/` (the sqlite layer), `spawn_env` (+ `login_env`), `spawn_settings`
(+ `env_profile`, `priority`), `tool_groups` (was `agent_api/groups.rs`),
`watcher`, `ignore_filter`, `worktree_key` (`relative_key`, was in
`review.rs`), `room_paths`, `resume` (the session-probe logic) and
`harness_kind` (re-exported from skein-proto). With them go the three
seams from phases 1a to 1c: `event_sink`, `stream_sink` and `paths`.

### Added by #581 part 1

- `fs`, `git`: the `_impl` logic and DTOs. The Tauri wrappers stay in the
  app's `commands/fs.rs` and `commands/git.rs`.
- `rooms`: the `load_rooms` logic; the wrapper stays in `commands/rooms.rs`
  (`todos.rs` is unchanged).
- `perf_hist`, and `perf_spans` (`SpanAgg`, `SpanSnapshot`,
  `REVIEW_DISCOVERY_BATCH`). The app's `perf_spans.rs` keeps the other
  statics and the drain.
- `design/`: `serve`, `rewrite`, `device`, `change_filter`, `entries` (the
  logic split out of the old `design/commands.rs`) and the `.js` shims. The
  app keeps `design/mod.rs` (a glob re-export) and `design/commands.rs`
  (the Tauri wrappers).
- `review` and `review/discovery`: baselines and discovery.
  `REVIEW_CHANGED_EVENT` and `ReviewChanged` are defined in
  `skein_daemon::review`; `agent_api/state.rs` re-exports them. The app
  keeps `review.rs` and `review/commands.rs` (4 Tauri wrappers).
- `review_surface` (the root is `review_surface.rs`) and everything under
  it except `commands.rs`. The app keeps `review_surface.rs` (a glob
  re-export), `review_surface/commands.rs` (15 Tauri commands).
  `element_agent_tests.rs` stayed behind until #582, when it moved too.

### Added by #581 part 2

- `pty/`: `PtyManager`, `procscan`, `priority` and the new `pty/opencode.rs`.
  The Tauri wrappers stay in `commands/pty.rs`.
- `harness_config`, `agents`, `harness_action_event`,
  `harness_actions_claude`, `harness_actions_opencode`,
  `harness_events_claude/`, `harness_events_opencode` (and its directory)
  and `harness_work_hermes`.
- `harness_actions_hermes`: the tail logic. The app keeps a file with its 3
  Tauri commands.
- `hermes_profile/`: the logic, with `entries.rs` split out of the old
  commands. The app keeps `hermes_profile/commands.rs` (3 Tauri commands).
- `opencode_sidecar/` including the new `start.rs`. The app keeps
  `exit_guard.rs`, which implements `tauri::Resource`, and the start
  command loop in `commands/opencode_sidecar.rs`, because
  `start_attempt`, `StartGuard` and `Ready` hold an `AppHandle`.
- Since #730 the command loop and `pick_free_port` are gone from the app: the
  daemon allocates the opencode port inside the argv commands and starts the
  sidecar from the spawn (`pty_spawn`, since #731 reached through
  `HarnessRunner::ensure_running`; `pty/opencode_prepare.rs`,
  `opencode_sidecar/launch.rs`). The argv builders live in `harness_argv/`.
- Small new modules: `agent_endpoint` (`HarnessIdentity`,
  `AgentApiEndpoint`, `AgentApiStatus`; `agent_api/state.rs` re-exports
  them), `spawn_env/state.rs` (`SpawnEnvState`, `home_dir`, payload),
  `spawn_env/lookups.rs`, `tls` (`install_rustls_provider`), `build_info`
  (`set_version`/`version`) and `harness_log` (context sizes).
- `build_info`: the version comes from the app's `build.rs`
  (`SKEIN_VERSION`), so the app passes it once at the top of `run()`.
- `perf_spans` gained `PTY_WRITE` and `PTY_CHUNK_SEND`; `resume` gained
  `profile_db`.

### Added by #582

- `agent_api/`: the axum server, `state`, `auth`, `verbs/`, `mcp`, `http/`
  and all its tests (`review_surface/element_agent_tests.rs` moved with
  it). The mail logic that used to sit in the Tauri wrappers is now
  `verbs/mail.rs` (`unread_mail_impl`, `last_status_by_room_impl`).
- `agent_api/client.rs`: the three seams that replaced
  `AgentApiState.app` (the `AppHandle`). Spawn settings are read from a
  shared `Arc<SpawnEnvState>`; `ClientRequests` sits behind
  `request_frontend` (the daemon asks the client something and waits for
  the answer); `WebviewCapture` takes the design screenshot, with the
  daemon's own `Rect` and `Shot` types.
- `daemon.rs`: `spawn_env` (step one) and `Daemon::build` (step two).
  `build` makes the harness config, database, managers and agent API and
  design preview state, and returns the two server futures instead of
  spawning them, since the daemon has no runtime of its own.
- `transport.rs`: `InProcessTransport { events, client, capture }`, the
  daemon-to-client half. Since #794 it also has the client-to-daemon half,
  the `DaemonLink` trait (`request`, `request_now`) and `InProcessLink`.
  The socket link is #795: `transport.rs` is now `transport/mod.rs`, with
  the socket server beside it. Since #800 only skeind uses
  `InProcessTransport` and `InProcessLink` (`crates/skeind/src/run.rs`):
  the in-process link is how the socket server reaches the dispatcher
  inside skeind. The app uses neither.
- `build_info` gained `set_commit`/`commit` and `profile_for_identifier`.

### Added by #794

- `skein-proto` `request/`: `Request` (one variant per command group, one
  file per group), `Reply` (`Json` or `Bytes`) and `Response`. A
  daemon-crate type in an argument travels as a JSON value.
- `skein-daemon` `dispatch/`: `Dispatcher` (`from_daemon`), one module per
  group, one exhaustive match, and `ClientStream`, the typed sink a
  streaming command passes beside its request.
- The app's 100 daemon-bound commands are forwarders over the managed
  link (`commands/link.rs`). Until #800 `setup/embed.rs` managed the link,
  the database, the sidecar manager and the spawn environment state; since
  #800 the managed link is the socket link, swapped by `daemon_conn`
  (`swap_link.rs`).

### Added by #795

- `skein-proto` `wire/`: `frame` (the 9-byte header, `FrameKind`, the two
  length limits), `hello` (`Hello`, `HelloReply`, the two-step version
  parse), `response` (`encode_response`, `decode_response`), `endpoint`
  (`Endpoint::for_profile`) and `error`. Golden tests pin the wire form.
- `skein-daemon` `transport/`: `transport.rs` became `transport/mod.rs`
  (content unchanged). New in it are `SocketServer` (`claim`, `attach`, `serve`; `bind` is both), the listeners
  (`listener_win.rs`, `listener_unix.rs`), `connection.rs`, `frame_io.rs`
  and the tests.
- Three new workspace crates. `skein-pipe` holds the Win32 calls for an
  owner-only named pipe (the fifth crate allowed `unsafe`; empty on other
  OSes). `skein-client` is the connecting side and must not depend on
  `skein-daemon`. `skeind` is the binary: `args.rs`, `run.rs` and
  `seams.rs` (stand-ins; `DroppedEvents` was one until #796, and `NoClient`
  and `NoCapture` are until #797).
- The app has `socket_link.rs`, a `DaemonLink` over a `Client`. It was
  unused until the cutover; since #800 it is the production path.

### Added by #796

- `skein-proto`: `streams.rs` (the stream item types, moved from the
  daemon and `skein-harness`) and `wire/stream.rs`; `wire/frame.rs` has
  the seven new kinds; `PROTO_VERSION` is 2.
- `skein-daemon` `transport/`: `outgoing.rs` (one queue and writer per
  connection, the backlog cap), `streams.rs` (the channel table and the
  socket `StreamSink`) and `events.rs` (the event subscription).
  `event_seq.rs` has `EventSubscriber`, `subscribe_live` and `unsubscribe`.
  `HelloInfo` has only `build`; the instance id is the sink's.
- `skein-client`: `request_stream` (and a blocking form), `request_ordered`,
  `request_now_blocking`, `subscribe` and `closed()`. It names no typed
  stream event: the app decodes the raw `StreamItem`s.
- `skeind`: `run.rs` passes the daemon's `SeqEventSink` to `attach`.
- The app: `socket_link.rs` carries streams (`socket_link/forward.rs`) and
  `request_now`; `socket_events.rs` forwards a subscription into the app's
  event sink. Both were unused until the cutover; since #800 they are the
  production path.
- Design: skeind-p2b-design.md, "Slice 7 as built (#796)".

### Added by #734

- `agent_api/verbs/`: `create_room`, `close_room`, `open_harness` and
  `close_harness` run in the daemon (`room_create/`, `room_close.rs`,
  `harness_control.rs`, `harness_build.rs`, `close_apply.rs`,
  `room_naming.rs`) over `RoomStore` and `HarnessRunner`, with no
  `request_frontend` round trip.
- `agent_api/token_lifecycle.rs`: a `RoomStore` observer that revokes a
  room's token when the room is archived or removed.
- `agent_api/daemon_handles.rs`: how the agent API reaches the store, the
  runner and the harness config (set once by `Daemon::build`).

### Added by #344

- `skein-proto`: `telemetry.rs` (scope, window, grouping and the
  `TelemetryRollup` reply) and `request/telemetry.rs`, the `telemetry` group
  (`rollup`); `PROTO_VERSION` is 17.
- `skein-daemon`: `db/telemetry/`, the one roll-up query, on the read-only
  `UsageReader`, and `dispatch/telemetry.rs`.
- The app: `commands/telemetry.rs` (`telemetry_rollup`), a forwarder.

## What stayed in the app, and why

- Every `#[tauri::command]` wrapper: `commands/*`, `resume.rs`,
  `agent_api/commands.rs` (4 commands, including `agent_request_complete`),
  `review/commands.rs`, `review_surface/commands.rs`, `design/commands.rs`,
  `hermes_profile/commands.rs` and `harness_actions_hermes.rs`.
- `agent_api.rs`, a re-export of the daemon's module plus `pub mod
  commands`.
- (Historical: `opencode_sidecar/exit_guard.rs`, which implemented
  `tauri::Resource`, is gone since #800.)
- `terminal_paths.rs` and `build_info.rs` (the app side of the version
  and commit hand-off).
- Client-only files: `open_request`, `os_notify`, `cli_shim`,
  `setup/{logging,window,menu}`, `updater_proxy`, `perf_cmds` and the other
  perf files.
- The Tauri impls of the seams: `tauri_event_sink.rs`,
  `tauri_stream_sink.rs` and `tauri_client.rs`
  (`TauriClientRequests` and `TauriWebviewCapture`; the only caller of
  skein-webshot). `tauri_paths.rs` is gone since #800.
- Since #800 also `daemon_conn/`, `daemon_proc.rs`, `socket_link.rs`,
  `socket_events.rs` and `socket_calls.rs` (see "After #800").
- (Historical: `setup/embed.rs`, the embed itself, replaced
  `shared_state.rs`, `setup/state.rs` and `setup/servers.rs`; #800 deleted
  it.)

The app no longer depends on axum, base64 or futures-util.

## After #800: the app is a socket client

#800 deleted the embed described in the next section. The app
(`skein-app`) no longer holds a daemon. `skeind` is a separate process
(`crates/skeind/src/run.rs` builds the daemon, its `Paths` from
`--data-dir`/`--resource-dir`, the `InProcessTransport` and
`InProcessLink`, and calls `start_rooms` at its own start). The app
connects over the local socket with `skein-client` (`daemon_conn/`:
connect, adopt, reconnect; `launcher.rs` spawns skeind and the
`skein-tray` helper from `daemon_proc.rs`), forwards commands through
`socket_link.rs`, takes events through `socket_events.rs` into its
`EventSink`, and answers the daemon's `design.*`, `files.dirty` and
screenshot calls in `socket_calls.rs`. The three seams that follow
(events, client requests, capture) now cross the socket. The section below
is the shape from #582 to #799, kept as history.

## The embed (#582, historical since #800)

The app was a client of a daemon that lived in its process. The
client-to-daemon direction was direct calls: a Tauri command wrapper took
the daemon's managed state and called into it. Since #794 it went through
the `DaemonLink` and the dispatcher (see skeind-p2b-design.md, Figure 5).
The daemon-to-client
direction goes through the three seams in `InProcessTransport`, each
implemented in the app over the `AppHandle`. Harnesses are separate
processes and reach the daemon's axum listener over localhost HTTP, on
`/mcp` and `/api/*`.

Figure: how the webview, the app and the daemon connect. Renders
`setup/embed.rs`, `tauri_client.rs`, `tauri_event_sink.rs` and
`agent_api/commands.rs` in the app and `daemon.rs`, `transport.rs` and
`agent_api/client.rs` in skein-daemon; non-normative, the text and the code
are authoritative.

```mermaid
flowchart LR
    WV["Webview (React)"]
    CMD["App command wrappers"]
    subgraph DAEMON["skein-daemon, in the same process"]
        STATE["Daemon state: db, managers, AgentApiState"]
        API["axum listener on 127.0.0.1"]
    end
    HAR["Harness CLIs (PTY children)"]
    WV -->|"1 invoke"| CMD
    CMD -->|"2 link, dispatcher"| STATE
    STATE -->|"3 EventSink"| WV
    STATE -->|"4 ClientRequests"| WV
    WV -->|"5 agent_request_complete"| CMD
    STATE -->|"6 WebviewCapture"| WV
    HAR -->|"7 HTTP /mcp and /api"| API
    API --> STATE
```

1. The webview calls a Tauri command.
2. The wrapper sends a `Request` over the `DaemonLink` to the dispatcher
   (#794); in process there is no wire.
3. The daemon pushes broadcast events (`skein://review-changed`,
   `skein://rooms-changed` and the rest) through `EventSink`.
4. When the agent API needs the webview to answer (`request_frontend`,
   since #734 only for the design verbs and `files.dirty`), it goes through
   `ClientRequests`, which the Tauri impl emits as `skein://agent-request`.
5. The webview answers through the `agent_request_complete` command, which
   resolves the pending request in `AgentApiState`.
6. `get_design_screenshot` asks `WebviewCapture` for a PNG of a rectangle.
7. A harness calls the daemon's listener over HTTP with its bearer token;
   the listener calls the same state.

## Re-export pattern

`app/src-tauri/src/lib.rs` declares each moved module as
`pub(crate) use skein_daemon::db;` (and the same for the others), and
`agent_api` re-exports `tool_groups` as `agent_api::groups`. Importers keep
their old paths. The app stays excluded from the workspace, so it is still
checked and tested through its own `--manifest-path`.

## Lints and the `test-support` feature

skein-daemon has its own `[lints]` table rather than `workspace = true`.
The values match the workspace (`unsafe_code = "forbid"`, clippy
pedantic) plus `missing_errors_doc` and `missing_panics_doc` allowed,
because this is app code moved as-is. The `test-support` cargo feature
exposes `db::test_support`; the app enables it as a dev-dependency so its
tests can build databases.

## Next

- #800 is done: the daemon runs detached (see "After #800").
- #582 is done: the agent API and the in-process transport are in
  skein-daemon. Phase 1 ends here. The socket transport and the
  handshake landed in #795, and the event stream, PTY streams and
  synchronous requests over the socket in #796. #797 added
  daemon-to-client requests and #800 the cutover.
