# app/src-tauri

The Tauri shell (`skein-app`): webview host and OS integration. The daemon
`skeind` runs in its own process and this app holds no daemon state beyond its
links to daemons (#800). This crate is excluded from the cargo workspace, so
fmt, clippy and test need their own `--manifest-path` run (see the root
CLAUDE.md, Conventions).

## Where the logic lives

- Server-side logic is in `crates/skein-daemon`, not here. The files here with
  the same names (`agent_api/`, `review*`, `resume.rs`, `harness_actions_hermes.rs`,
  `design/`, `hermes_profile/`, `commands/`) hold `#[tauri::command]` forwarders.
  Read and change the rules in the daemon crate.
- Old paths that still resolve: `lib.rs` has `pub(crate) use skein_daemon::{db,
  event_sink, git, harness_kind, pty, room_paths, stream_sink}`, and
  `agent_api.rs` does `pub use skein_daemon::agent_api::*`. Other moved modules
  (fs, watcher, spawn_env, harness_*, ...) have no re-export: import from
  `skein_daemon`.
- A `commands.rs` submodule stays `pub mod`: `generate_handler!` needs the
  hidden macro next to each command, which a `pub use` does not carry.

## Module map (only what names do not say)

- `lib.rs`: plugin chain plus the one `generate_handler!` list (#456).
- `setup.rs` + `setup/`: ordered boot. `setup/connect.rs` starts the skeind link.
- `daemon_conn/`, `hosts/`, `design_forward/`: each has its own CLAUDE.md.
- `daemon_proc.rs`: finds and spawns `skeind` and `skein-tray`.
- `socket_link.rs`, `socket_events.rs`, `socket_calls.rs`: the only path to a
  daemon (#800).
- `tauri_event_sink.rs`, `tauri_stream_sink.rs`, `tauri_client.rs`: the Tauri
  implementations of the daemon's seams (#577, #578, #582). See
  `docs/skeind-event-sink.md`, `skeind-stream-sink.md`, `skeind-paths.md`.
- `build_info.rs`: the one source of version and commit (`build.rs` emits it).

## Boot (`setup.rs`)

- Order is behaviour: logging, Windows toast registration (a cold `-Embedding`
  launch waits on it with a timeout, #155), updater proxy, daemon connection,
  design forwarder, hosts (needs the daemon set and the forwarder), window,
  open request (needs the link), menu, perf.
- `setup/connect.rs` waits at most 10 s for the first connect and never fails
  setup: a missing or mismatched daemon is a state the webview shows.
- No embedded daemon, agent-API server or instance lock here (#800).
- `tauri-plugin-single-instance` is registered first: a second launch must be
  turned away before anything else starts (two Skeins on one `skein.db` erase
  each other's rooms).
- `capabilities/default.json` must keep `allow-close` and `allow-destroy`, or
  every close path dies silently (#196; a test in `lib.rs` pins it).
- Logs: daily `skein.log.*` in `app_log_dir()` plus stderr; `RUST_LOG`
  overrides `info`. A dead stderr is ignored (#908). `may_log` is a separate
  layer so no `RUST_LOG` can put a device token in the log (#1109).

## Commands (`commands/`)

- Every daemon-bound command is a forwarder (#794): build a `Request`, send it
  over the daemon's link, same name and params. Logic goes in skein-daemon's
  `dispatch/`.
- A forwarder takes `daemon: DaemonArg` (#985). The parameter must be named
  `daemon` (it is the JS argument key); absent or null is the local daemon. The
  webview passes it on every room-, harness- and folder-bound call (#986).
- Sync commands that must keep call order (PTY write, resize, redraw) use
  `send_ordered` (#907): no command blocks the main thread on the daemon.
- A stream command passes the page's `pageGen` (`call_json_stream`), see below.
- `commands/hosts.rs` (#987) is shell-only; its errors are `HostError`.

## The socket to skeind

- `socket_link.rs` is a `DaemonLink` over `skein-client`. It lives here because
  `skein-client` must not depend on `skein-daemon`. `request_now` (blocks up to
  10 s) is kept for the trait; no command uses it (#907).
- `socket_link/page_streams.rs` (#902): Tauri's `Channel::send` keeps returning
  `Ok` after its page is gone, so the page's boot call `page_streams_reset`
  aborts the old forwarders (that sends `StreamClose`). Do not switch the
  trigger to Tauri's page-load event: a navigating child iframe (design pane)
  might fire it and close every live terminal. Generations come from the page
  (#933), so a late command of an old page is closed on registration.
- `socket_calls.rs` answers the daemon's `design.*`, `files.dirty` and
  screenshot calls. Pending calls are keyed by (daemon id, call id);
  `agent-request` carries `daemon`, echoed in `agent_request_complete` (#985).
  Its 30 s TTL is above the daemon's longest ask timeout (10 s).

## Helper processes (`daemon_proc.rs`)

- Helpers are the `bundle.externalBin` names beside the app exe, spawned
  detached with `std::process::Command`, not Tauri's sidecar API.
- On a macOS bundle the tray lives in `Contents/Helpers/` (#917): an
  NSApplication in `Contents/MacOS/` hijacks Finder and Dock reopen.
- `app/scripts/build-sidecars.mjs` builds them into the gitignored `binaries/`
  (+ `macos-helpers/`), one name per build profile (#293). `build.rs` writes a
  zero-byte placeholder for a missing one so plain cargo builds work;
  `resolve_path` rejects a placeholder.

## Opening from outside (`open_request.rs`, `open_request/`, #255)

- argv, `<scheme>://open?path=` links and second launches go into one
  latest-wins pending slot; the window is raised and the webview poked
  (`skein://open-request`, no payload). It takes the slot
  (`open_request_take`) on the poke once rooms are loaded and once after
  hydrate, so a cold launch's path waits for the rooms.
- Resolved at take time over every stored room (the daemon's `rooms` `list`),
  canonicalizing both sides: deepest owning folder wins, an open room beats an
  archived one, a room under the path never counts. Never matched: a retired
  room (#417), and a room whose folder now holds another repo (#418, checked on
  disk, not from `Room.gate`).
- Scheme and command differ per build profile (`skein`, `skein-local`,
  `skein-dev`).
- `<scheme>://room/<id>[?daemon=<id>][&harness=<id>]` jumps to a room (#812,
  #986). No `daemon` means the local one; Rust does not check the id.
  `open_request_resolve_link` resolves one clicked in a terminal (#821).
- `cli_shim.rs` installs the `skein` command: a sh script in `~/.local/bin`,
  on Windows a `.cmd` plus a user `PATH` entry (#397). It only overwrites or
  removes a file carrying its `MARKER`.

## Terminal path links (`terminal_paths.rs`, #704, #991)

- `resolve_terminal_paths`: the local daemon is answered on this disk and is
  not scoped to rooms (agents' screenshots and scratch files live outside the
  worktree). A remote daemon is asked (`fs.resolvePaths`); never stat a remote
  path here.
- `open_terminal_path` (the OS opener) is refused `local_only` for any daemon
  but the local one.

## `harness-config/`

What Skein injects so an agent CLI finds the review API (#215): the Claude
plugin (MCP config, hooks, status line, skein-review and skein-mail skills),
`opencode/opencode.json` (v1) and `opencode.v2.json` (v2, #695), and the Hermes
hooks. A new file must be listed in `tauri.conf.json` `bundle.resources` or it
is not shipped. Injection rules: `crates/skein-daemon/src/harness_config/`.
