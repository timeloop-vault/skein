# skeind P2b: detached local mode (#584)

Status: design proposed 2026-11-18. All seven questions were decided by
Stefan on 2026-11-18 (D1 to D7 below); a few details stay open (see
"Still open"). Slices 1 to 11 are built (through #800); slice 12 (#801)
is the docs update. Child issues #793 to #801 are filed.
Epic: #575. Design: docs/skeind-design.md. Recon:
docs/skeind-recon.md (section 3 for the protocol surface, section 5 for
the emulator). P2a: docs/skeind-p2-design.md (#583).
Terminal design: [skeind-terminal-design.md](skeind-terminal-design.md).

P2b is the first phase that gives a user something new. The Skein
desktop app and its daemon become two processes. The daemon, `skeind`,
outlives the app. Quit the app and the harnesses keep working. Relaunch
and every terminal shows its screen again.

It depends on #583 (P2a). P2a made the daemon able to run a harness
with no client. P2b makes the daemon survive the client. #583 stays
open until a dogfood pass of v0.5.9 is done, so the later slices below
wait for it.

It absorbs three thin-client issues of epic #751 that say "with #584":

- #757: a seq on `RoomsChanged` and a rooms snapshot on connect. Folded
  into slice 4.
- #759: a two-way reconcile, and by D5 the daemon starting every open
  room's harnesses at its own start. Slice 3.
- #760: `SinkSlot` becomes N subscribers fed full-redraw frames, with
  one size owner. Folded into slice 1 (T-3).

It leaves two things alone. The network transport and device tokens
are #585. The client becoming a pure projection of daemon state is
#758, which depends on #757 and is not part of this work. #785 removed
boot preparation after #758.

## Goals and Non-goals

Goals:

- Quit the app and the harnesses keep working.
- Relaunch and every terminal shows its screen, then goes live.
- Several local clients can use one daemon at once. The daemon is the
  only writer of room and harness records (decided 2026-11-13).
- A versioned handshake from day one.
- The daemon does what the app does today, including starting every
  open room's harnesses at its own start (D5). The app holds no logic
  that the UI or the link does not need.

Non-goals:

- An embedded mode kept beside the detached one (D1).
- A network transport and device tokens (#585).
- Harnesses surviving a daemon crash. Durability comes from session
  resume, not from PTY survival (epic #575).
- The client becoming a projection of daemon state (#758).
- Approvals while unattended (#587).
- Any git mutation. Skein performs none (D9 on #52).

## Decisions

Each was asked of the user and decided on 2026-11-18. The rest of this
doc follows from them.

### D1. Detached is the only mode

Decided by Stefan, 2026-11-18.

**Decision.** `skeind` as a separate process is the default from the
release that ships it, with no way back and no embedded mode kept. In
his words: if we need to go back we revert code, we do not keep two
paths of code.

**Reason.** Two product paths double what must be tested, and the
embedded one would rot.

**Rejected.**
- An opt-in switch first, with the default flipped later (the doc's
  earlier recommendation).
- A permanent opt-in.

**Consequences.**
- No Settings switch between embedded and detached exists at any point.
- The preparatory slices still land on main in embedded form, so main
  stays shippable. One cutover slice switches the app to the socket and
  deletes the embedded path (`app/src-tauri/src/setup/embed.rs` and the
  in-process link as a product path). An in-process link may survive
  only as a test fixture.
- The dev profile (`tauri dev`) also runs two processes.
- Rollback is a revert of the cutover.
- The terminal redesign uses a temporary developer flag, not a Settings
  switch. This is a deliberate exception to the "opt-in switch first"
  rejected above, decided by the user on 2026-11-18. It is limited to
  the terminal path, it is developer-only, and slice T-6 deletes it
  (see [skeind-terminal-design.md](skeind-terminal-design.md), T4).

### D2. A re-attaching view gets full styled scrollback

Decided by Stefan, 2026-11-18.

**Decision.** On attach the client receives the styled scrollback
history and the visible screen as its first frame, then frames.

**Reason.** A reconnected terminal should look as if it never
disconnected.

**Rejected.**
- The visible screen only (the earlier recommendation).
- Plain-text history.

**Consequences.** The mechanism was revised on 2026-11-18 after the
slice 1 gate (#793) found mismatches between `vt100` and xterm.js that
cannot be fixed without patching an emulator. The daemon's engine is
now the only parser of PTY output, and the engine is
`alacritty_terminal`. See
[skeind-terminal-design.md](skeind-terminal-design.md) (T1 to T3). The
history bound of 5000 rows stays.

### D3. Daemon lifecycle

Decided by Stefan, 2026-11-18.

**Decision.** The app starts the daemon at its first start, if none is
already running on the machine for that profile. The daemon then runs
until it is stopped. It does not exit by itself when idle. An option in
the app, off by default, makes the app stop the daemon when the app
quits, for users who want today's behaviour where harnesses end with the
app. The daemon is visible to the user while the app is closed, through
a tray icon with options (D4).

**Reason.** Harnesses that outlive the app are the point of P2b, and an
idle exit would end them without anyone asking.

**Rejected.**
- Exit when idle (the earlier recommendation).
- An OS login service.

**Consequences.** An explicit stop path from the app option, from the
tray and from the update flow. A stop names the running harnesses
first.

### D4. The tray icon is a separate helper process

Decided by Stefan, 2026-11-18.

**Decision.** `skeind` stays fully headless. A small helper, working
name `skein-tray`, connects to the daemon like any client (`client_kind:
tray`) and shows the icon and its menu: open Skein, how many harnesses
are running, stop the daemon and its harnesses.

**Reason.** The daemon binary stays free of GUI code, for the headless
remote host of #585.

**Rejected.**
- The `skeind` binary drawing its own icon (the earlier
  recommendation).
- The app staying alive in the tray.

**Consequences.**
- A third executable to bundle, start, update and stop.
- The icon can die while the daemon lives. So the app restarts the
  helper on launch when the daemon is up and the helper is not, and the
  helper exits when its socket closes.
- Proposed, not confirmed: the app starts both `skeind` and the helper.
- Decided in its slice (#799), by Stefan on 2026-12-04: not a windowless
  Tauri binary but `tray-icon` on the `tao` event loop, a plain workspace
  binary. See "Slice 10 as built (#799)".
- Risk: Linux tray support depends on the desktop environment.

### D5. The daemon starts what the app starts today

Decided by Stefan, 2026-11-18. Corrected the same day, after an earlier
draft of this decision misread "exactly as today".

**Decision.** "Exactly as today" is about functionality, not about who
triggers it. The app becomes a thin UI: no logic lives in it unless the
UI or the link to the daemon needs it. Whatever the app does today, the
daemon does. So when the daemon starts, it starts every harness of
every open room itself, with resume, without waiting for a client. It
already holds the knowledge: the room and harness records, and the argv
derived from the record at spawn (#752).

**Reason.** The user wants the daemon to be the product and the app a
view of it. A daemon that waits for a view to ask keeps launch logic in
the client.

**Rejected.**
- The daemon spawning nothing until a view or an agent verb asks (an
  earlier draft of this decision, a misreading of "exactly as today").
- Starting only the harnesses marked as running at the last exit.

**Consequences.**
- #759 (two-way reconcile; today `reconcile` only stops) IS part of
  #584 again, in its simplest form: at start the daemon ensures every
  PTY harness of every open (not archived) room runs. A richer
  per-harness desired state and restart generation stay as #759
  describes them. The slice implements #759 and closes it, or leaves
  the remainder there.
- The checks the app runs today before any harness mounts must be in
  the daemon, or it would start harnesses the app would have blocked.
  Verified paths: the repo identity check is
  `app/src/repoIdentity.ts` `compareIdentity`, run at hydrate
  (`useRoomsHydrate.ts`, `roomsStoreProbe.ts`), unarchive and repoint
  (`useRoomsRepoIdentity.ts`); a mismatched room shows
  `RepoMismatchCard` and mounts nothing. The missing-folder check
  (#164) is `app/src/missingFolder.ts` with `MissingFolderCard`, fed
  from `missingFolders` in `useRoomsStore.ts`. The daemon already has
  the spawn-time half: `harness_runner/gates.rs` `SpawnPlan::from_record`
  refuses `FolderMissing` and `RepoMismatch`, using `check_identity` in
  `crates/skein-daemon/src/git.rs` (an unknown identity passes). What
  is not in the daemon is the hydrate-time work: backfilling a stored
  identity for rooms that lack one, and the flags the UI shows. The
  slice moves that, with the app's vitest tables as the spec. The
  remainder was built in #842, see "Slice 3 remainder as built (#842)".
- A harness started with no view needs a terminal size. Proposed: the
  last known size, stored on the harness record as a daemon-owned field
  (`#[serde(default)]`), with a fixed default when none is stored. The
  first attaching client becomes the size owner and resizes. Built in
  #842 with 24x80 as the default.
- Each start-time resume is marked in the event stream, as #584's
  acceptance asks. Built in #842 as `skein://harness-started`.
- If the daemon itself dies while no app is running, nothing restarts
  the daemon. The next app launch starts it and everything comes back.
  That is the limit of durability here.
- This matches the #584 issue text and epic #575's durability wording.
  It supersedes the P2a wording "a harness starts on its first
  request" for daemon start. The docs slice updates
  `docs/skeind-p2-design.md` and CLAUDE.md's "spawns nothing; a harness
  starts on its first request" sentence (done in #801).

### D6. An app update stops the daemon

Decided by Stefan, 2026-11-18.

**Decision.** Installing an update warns which harnesses are running,
stops the tray helper and the daemon, installs, and the new app starts
the new daemon. Harnesses resume. A `hello` version mismatch never
half-works: the app offers the same restart.

**Reason.** It is today's behaviour, with one version on both sides.
The Windows installer cannot replace a running executable (stated in
CLAUDE.md for #293; not re-tested here).

**Rejected.** The old daemon keeps running across an update.

**Consequences.** The update flow in `app/src/exitGuard.ts` gains a
stop step for both processes. The risks list carries the installer
hazard.

### D7. Local transport

Decided by Stefan, 2026-11-18.

**Decision.** A named pipe on Windows and a unix domain socket on macOS
and Linux. Auth is by filesystem permissions.

**Reason.** It is the epic's standing decision, and it needs no secret
on disk and no port.

**Rejected.** Loopback TCP with a token file.

**Consequences.** Two listener types (tokio has both). The pipe ACL and
the socket mode are tested per OS.

## Still open

- The engine's gate (T-1). `alacritty_terminal` is decided (T3), but
  nothing has been run; see the terminal doc.
- The tray helper's behaviour on Linux desktops. Its toolkit is decided,
  see "Slice 10 as built (#799)"; no Linux desktop has been tried yet.
- Where the stop-on-quit option is stored (see "Settings and state").
- (Closed in #983: see D15 in skeind-p3-design.md. A keystroke from any
  client counts. The focus mute is the 800 ms induced-output mute, kept
  per client connection: output is muted while any client's window is
  live, and a connection's windows are dropped when it closes. Hermes
  screen reading moved to the daemon's engine, so no client reports
  it.) How phase inputs from several clients combine.
- Whether #583 closes before the dispatcher slice starts.
- (Closed in #842: 24x80 when nothing is stored, see "Slice 3 remainder
  as built (#842)".) The default terminal size of a harness the daemon
  starts with no stored size.
- Whether a harness the user had exited (post-exit state) is started
  again at daemon start. Proposed: yes, as an app launch does today.

## Today (at design time, before #794-#800)

Note: skeind is now a binary (`crates/skeind`), and `setup/embed.rs` and
`tauri_paths.rs` were deleted in #800; see "Slice 11 as built (#800)".

The daemon is a library, not a program. `crates/skein-daemon` has no
`[[bin]]`. The app builds it in `app/src-tauri/src/setup/embed.rs` with
`Daemon::build(paths, spawn_env, identifier, InProcessTransport)`
(`crates/skein-daemon/src/daemon.rs`). It `app.manage`s each piece and
spawns the two server futures that `build` returns.

`InProcessTransport` (`crates/skein-daemon/src/transport.rs`) holds
three things: an `EventSink`, a `ClientRequests` and a `WebviewCapture`.
There is no transport trait yet.

The seams the daemon already has:

| Seam | Shape | Tauri impl |
| --- | --- | --- |
| `EventSink` | `emit_json(event, payload)`, a broadcast | `app/src-tauri/src/tauri_event_sink.rs` |
| `StreamSink<T>` | `send(item)`, one stream a call opens | `app/src-tauri/src/tauri_stream_sink.rs` |
| `ClientRequests` | `is_attached`, `send` (daemon asks the client) | `app/src-tauri/src/tauri_client.rs` |
| `WebviewCapture` | `capture` (native PNG of a rectangle) | `app/src-tauri/src/tauri_client.rs` |
| `Paths` | a struct: `data_dir`, `resource_dir` | `app/src-tauri/src/tauri_paths.rs` |

Commands. `app/src-tauri/src/lib.rs` registers 117 Tauri commands in 26
groups. About 12 are client-only: `updater_proxy` (4), `cli_shim` (3),
`os_notify` (2), `open_request_take`, `window_raise_main` and
`app_restart`. The other 105 or so call into daemon state. The largest
groups are review_surface (15), spawn_env (12), git (12), harness_log
(6) and resume (6).

PTY output. `crates/skein-daemon/src/pty/sink_slot.rs` has `SinkSlot`,
which holds at most one `Box<dyn StreamSink<PtyEvent>>`. The last attach
wins. With no sink, output is dropped and the daemon answers the cursor
query `ESC[6n` with a fixed `ESC[1;1R`. On the raw path on Windows the
slot answers ConPTY's startup query itself whether or not a view is
attached and strips it from the stream (#850); later queries keep this
rule (docs/skeind-p2-design.md, "Startup cursor query (#850)"). `HarnessRunner` has
`ensure_running(..., sink)`, `detach_view` and `stop_harness`
(`harness_runner/mod.rs`). A view that attaches again starts blank and
forces a repaint with a one-row resize
(`app/src/terminalRepaint.ts`).

Events. `EventSink` carries `skein://rooms-changed`, `harness-phase`,
`mail-changed`, `mail-held`, `review-changed`, `delivery-seam`,
`agent-room-created`, `agent-request`, `harness-permission`,
`harness-session-start`, `harness-session-end`, `harness-hermes-hook`
plus the unprefixed `harness-action`. (An `opencode-sidecar-exit` event
was listed here when this section was written; it was removed in #810 and
nothing emitted it after, #887.) Only
`skein://harness-phase` has a seq. It is process-wide and sits on
`PhaseUpdate` (`harness_phase/stream.rs`). `rooms-changed` has none.
`Room.revision` is per room.

Wire version. `PROTO_VERSION: u32 = 1` (at design time; 5 since #800) exists in
`crates/skein-proto/src/lib.rs`. Nothing uses it.

Agent API. An axum server on `127.0.0.1:0` inside the daemon. Tokens
are revoked wholesale at daemon build and per room on archive
(`agent_api/token_lifecycle.rs`). By D1 of the P2a doc a token lives as
long as the daemon.

App exit. `app/src/exitGuard.ts` `prepareExit` flushes rooms before
quit and before an updater install. `RunEvent::Exit` stops only the
opencode sidecars. PTYs die with the process. The single-instance plugin
is registered first in `lib.rs`.

Paths. `data_dir` is the per-profile app data dir. There are three build
profiles with their own identifiers (see CLAUDE.md, "Running it").
`skein.db` and `settings.json` live there. Logs are set up client-side
(`setup/logging.rs`), not through `Paths`.

Windows. The NSIS installer refuses to install while any process with
its own exe name runs (#293). The local-release profile renames its exe
for that reason.

## Target

Two long-lived processes, plus the small tray helper (D4). The app
keeps the window, the webview and the client-only commands. It holds
one connection to `skeind`. `skeind`
holds everything P2a moved into the daemon. The agent CLIs stay
children of `skeind`, so they keep running when the app goes.

```mermaid
flowchart LR
    subgraph A["App process"]
        WV["Webview"]
        SH["Tauri shell, client-only commands"]
        LK["Daemon link"]
    end
    subgraph A2["Tray helper process"]
        C2["skein-tray, a second client"]
    end
    subgraph S["skeind process"]
        DSP["Dispatcher"]
        RS["RoomStore"]
        HR["HarnessRunner"]
        PS["PhaseService"]
        PD["Prompt delivery"]
        PT["PTYs, one engine each"]
        API["Agent API on loopback HTTP"]
        DB[("sqlite, skein.db")]
    end
    CLI["Harness CLIs"]
    WV -- "Tauri IPC" --> SH
    SH --> LK
    LK -- "one local socket" --> DSP
    C2 -- "one local socket" --> DSP
    DSP --> RS
    DSP --> HR
    RS --> DB
    HR --> PT
    PT --> CLI
    PT --> PS
    PS --> PD
    PD --> PT
    CLI -- "MCP over HTTP" --> API
    API --> RS
```

Figure 1: the app and the tray helper as clients of `skeind` over the
local socket. Renders sections "Target" and "The protocol"; the text is
authoritative (non-normative).

1. The webview talks Tauri IPC to its own shell, as today. It never
   opens the socket.
2. The shell forwards daemon-bound commands over the link. It keeps the
   client-only commands to itself.
3. One local socket carries requests, the event stream and PTY
   channels. Any number of clients can connect. The tray helper is the
   second one (D4); it uses requests and events only, no PTY channels.
4. The dispatcher in `skeind` is the only entry into the daemon. The
   agent API keeps its own loopback HTTP listener for the harness CLIs.
5. Harness CLIs are children of `skeind` and reach the agent API with
   MCP over HTTP, as they do today.

## The protocol

One connection per client carries three things:

- Requests. Client to daemon, and also daemon to client for the design
  verbs, `files.dirty` and the webview capture.
- The event stream (next section).
- PTY channels (the section after).

Framing. Length-prefixed frames. Requests and events are JSON. PTY
bytes and file bytes are binary frames, with no base64. Each frame
carries a small header: a kind, a channel id and a length.

Handshake. The client sends `hello { proto_version, client_kind,
capabilities }`. The daemon answers with its own `proto_version`, its
build, and a daemon instance id. The instance id is new on every daemon
start. A client uses it to tell "same daemon, resume with `since=seq`"
from "new daemon, take a fresh snapshot". `PROTO_VERSION` finally gets a
user. A `proto_version` mismatch never half-works: the daemon refuses
the connection and names both versions.

Client inputs. Each `harness_phase_input` (keystroke, screen reading,
focus mute and the rest) is stamped by the daemon with the connection's
client id, as the P2a doc assumed. How inputs from several clients
combine was settled in #983 (see D15 in skeind-p3-design.md).

Capabilities say which daemon-to-client requests this client can
answer. The set is the design pane, the webview capture, and Files
buffers. With several clients, the daemon asks the ones that declared
the capability and takes the first answer. With none, it refuses
`no_client`, as it does today. Two requests do not take "the first
answer": `files.dirty` needs every capable client to answer, and the
capture asks one client at a time. See "Slice 8 as built (#797)".

Request dispatch. One dispatcher in the daemon, `dispatch(Request) ->
Response` (built in slice 5, see "Slice 5 as built (#794)"). The
in-process link is the only caller until slice 6. From
slice 6 to the cutover (slice 11) both exist on main, and only the
in-process one ships. After the cutover only the socket is a product
path (an in-process link may remain as a test fixture). The roughly 105 daemon-bound Tauri commands become
thin forwarders in the shell and keep their names, so the webview does
not change. Request and response types live in `skein-proto`. The
in-process link keeps working with the same dispatcher, which is what
lets every earlier slice ship in embedded form.

Auth. The local socket is protected by filesystem permissions (epic
#575). The transport is D7: a named pipe on Windows, a unix domain
socket elsewhere.

## Slice 5 as built (#794)

The request path now exists, in embedded form (as built then; since #800
the app reaches it over the socket). A daemon-bound command
goes through a link and a dispatcher, never into the daemon's state
directly.

- Types, in `skein-proto` `request/`. `Request` is one enum with a
  variant per command group (19 groups: rooms, git, fs, pty, runner and
  so on), each group an enum in its own file. `Reply` is `Json` or
  `Bytes` (for the commands that return an image). `Response` is
  `Result<Reply, String>`, the error being the command's own message. An
  argument whose type lives in the daemon crate travels as a JSON value;
  the dispatcher deserializes it. No DTO moved for this.
- Dispatcher, in `skein-daemon` `dispatch/`. `Dispatcher::from_daemon`
  takes shared handles from a built `Daemon`. There is one module per
  group and one exhaustive match in `dispatch`, so a new `Request`
  variant does not compile until it is handled.
- Link, in `transport.rs`. The `DaemonLink` trait has two methods.
  `request` is async. `request_now` is for commands that are plain `fn`
  today and must stay FIFO (`pty_write`, `pty_resize`). The in-process
  `InProcessLink` implements `request` by calling the dispatcher. It
  implements `request_now` by polling the same dispatch future once; if
  the request would yield, it returns an error naming the command.
- Streams. A command that opens a stream (a PTY attach, the Claude and
  opencode event adapters, a watcher) passes a `ClientStream` beside its
  request: `Unit`, `Pty`, `Claude` or `Opencode`, each a typed
  `StreamSink`. The shell wraps its Tauri `Channel` in the sink, so the
  events go back to the webview channel without passing through `Reply`.
- Forwarders. 100 of the 119 Tauri commands are daemon-bound. Each keeps
  its name and parameters and builds a `Request`. The helpers are in
  `app/src-tauri/src/commands/link.rs`: `call_json`, `call_json_stream`,
  `call_bytes` and `now_json`, over the managed `Link`
  (`Arc<dyn DaemonLink>`). The other 19 are app-only and unchanged.
  `setup/embed.rs` builds the dispatcher and manages the link, the
  database, the sidecar manager and the spawn environment state.

```mermaid
flowchart LR
    WV["Webview"]
    IPC["Tauri IPC"]
    subgraph APP["App process, the shell"]
        FW["Forwarder command, same name"]
        LK["Link: DaemonLink"]
        IP["InProcessLink"]
        SK["Socket link, #795"]
    end
    subgraph DMN["Daemon code"]
        DSP["Dispatcher::dispatch"]
        GRP["Group module, e.g. dispatch/pty"]
        RS["RoomStore"]
        HR["HarnessRunner"]
        PT["PtyManager"]
        DB[("Database")]
    end
    WV -- "1 invoke" --> IPC
    IPC --> FW
    FW -- "2 Request, ClientStream" --> LK
    LK --> IP
    LK -.-> SK
    IP -- "3 call" --> DSP
    SK -.-> DSP
    DSP --> GRP
    GRP -- "4" --> RS
    GRP --> HR
    GRP --> PT
    GRP --> DB
    PT -- "5 stream sink" --> WV
```

Figure 5: the path of one command after slice 5. The dashed socket link
is slice 6 (#795), a second implementer of the same trait that reaches
the same dispatcher. Renders section "Slice 5 as built (#794)"; the text
is authoritative (non-normative).

1. The webview invokes the command through Tauri IPC.
2. The forwarder builds a `Request` and hands it to the managed link,
   with a `ClientStream` if the command opens a stream.
3. `InProcessLink` calls `Dispatcher::dispatch`, which matches on the
   group and calls the group module.
4. The module works on the daemon's pieces and returns a `Response`,
   which the forwarder unwraps for the webview.
5. A stream's events do not come back as the reply. The sink the
   forwarder passed writes them to the webview's channel.

Left as it was. `open_request.rs` still reads the database from the
app. The daemon-to-client half (`ClientRequests`, `WebviewCapture` and
the `EventSink`) is unchanged. The link trait is in `skein-daemon`, not
in the client crate, because `ClientStream` names daemon event types
(`PtyEvent`, `ClaudeEvent`, `OpencodeEvent`). Slice 6 (#795) decided
how the client crate names them; see "Slice 6 as built (#795)".

## Slice 6 as built (#795)

The daemon now has a binary and a local socket, and the app has a client
for it. The app still runs its daemon in process. Nothing ships over the
socket yet.

- Wire, in `skein-proto` `wire/`. Pure data and pure functions: serde and
  `serde_json`, no tokio. Everything both sides must agree on lives here:
  the frame, the hello, the response envelope and the endpoint name.
- Pipe, in the new `skein-pipe`. The fifth crate allowed `unsafe`, on the
  same terms as `skein-procprio`. It holds the Win32 calls for an
  owner-only named pipe: the user's SID, a security descriptor, reading the
  DACL and owner back. `skein-daemon` and `skein-client` keep `forbid`, so
  the raw calls cannot live in them. The crate is empty on other OSes.
- Server, in `skein-daemon` `transport/`. `transport.rs` became
  `transport/mod.rs` with its content unchanged. New beside it:
  `SocketServer` (`claim`, then `attach`, then `serve`; `bind` is both in
  one call), a listener per OS
  (`listener_win.rs`, `listener_unix.rs`), `connection.rs` (the hello and
  the request loop) and `frame_io.rs`. The handler is an
  `Arc<dyn DaemonLink>`, so the real `InProcessLink` plugs in and a test
  can plug in a fake.
- Client, in the new `skein-client`. `Client::connect(&Endpoint, Hello)`
  and `client.request(Request)`. It depends on `skein-proto`, tokio and, on
  Windows only, `skein-pipe`. It does not depend on `skein-daemon`, so a
  tray helper, a CLI or a mobile bridge can reuse it without the engines.
- Binary, in the new `skeind`. A thin `main`. `args.rs` parses three
  required arguments with no defaults: `--identifier`, `--data-dir` and
  `--resource-dir`. `run.rs` mirrors `setup/embed.rs` (deleted in #800) step for step, with
  one change of order. It claims the endpoint first
  (`SocketServer::claim`), before the spawn environment and
  `Daemon::build`. Then it builds the `Daemon` and wraps its dispatcher in
  an `InProcessLink`. Then it attaches the handler (`ClaimedEndpoint::attach`),
  before anything starts harnesses, serves until Ctrl+C, and flushes the
  rooms. The claim comes first because building the daemon revokes every
  agent token and sweeps the opencode sidecars. A second `skeind` on a live
  profile must be refused before it builds anything. A client that connects
  between the claim and the attach waits for its hello reply until the
  attach. `seams.rs` holds the stand-ins for what the socket does not carry
  yet: `DroppedEvents` (the event stream; since slice 7 it is only the
  in-process sink, and socket clients get events through subscribers, see
  "Slice 7 as built (#796)"), `NoClient` (design
  verbs and `files.dirty` refuse `no_client`, #797) and `NoCapture` (the
  webview capture, #797).
- App, in `socket_link.rs`. `SocketLink` implements `DaemonLink` over a
  `Client`. It is in the app because `DaemonLink` and `ClientStream` belong
  to `skein-daemon`. Nothing built it until the cutover (as built then; since
#800 it is the app's production link).

### The frame

Every frame has a 9-byte header, big-endian, then the payload: the kind
(`u8`), the channel (`u32`) and the payload length (`u32`).

| Kind | Byte | Direction | Payload | Channel |
| --- | --- | --- | --- | --- |
| `Hello` | `0x01` | client to daemon | JSON | 0 |
| `HelloReply` | `0x02` | daemon to client | JSON | 0 |
| `Request` | `0x10` | client to daemon | JSON `Request` | the client's request id |
| `ResponseJson` | `0x11` | daemon to client | JSON envelope | the request's id |
| `ResponseBytes` | `0x12` | daemon to client | raw bytes | the request's id |

The request id is non-zero and unique among that client's requests in
flight. Two limits apply. A hello or its reply is at most 64 KiB
(`MAX_HELLO_LEN`). Any other frame is at most 64 MiB (`MAX_FRAME_LEN`). An
unknown kind or a longer length is a protocol error, found from the header
alone, before any payload is read. Slice 6 defined only the five kinds
above. The kinds from `0x20` up came with #796 (see "Slice 7 as built
(#796)").

### The hello

The client sends the first frame, within 5 seconds of connecting:

    {"protoVersion": 2, "clientKind": "app", "capabilities": ["design"]}

`clientKind` is `app`, `tray` or `cli`. A capability is `design`,
`capture` or `filesDirty`: which daemon-to-client requests this client can
answer. The daemon records them per connection and reads them from #797 on.

The daemon answers with one `HelloReply`, tagged by `status`:

    {"status":"ok","protoVersion":2,"build":"0.2.9","instanceId":"..."}
    {"status":"refused","protoVersion":2,"clientProtoVersion":1,"message":"..."}

The `instanceId` is the one `SeqEventSink` already holds (#757), new on
every daemon start. A `refused` reply is followed by a close. Its message
names both versions.

The rule is an exact match of `PROTO_VERSION`, which was 1 in slice 6 and
is 2 since slice 7 (5 since #800), and has its first user here. Any incompatible change to the header, the kinds, the
hello, `Request` or the response envelope bumps it.

Some parts are frozen across all versions, so a mismatch can always be
named: the 9-byte header, the kinds `0x01` and `0x02`, and the
`protoVersion` field of both hello messages. Both sides therefore parse in
two steps. Step one reads only `protoVersion` (`peek_proto_version`, other
fields ignored). Only when it matches does step two parse the full message.
A future hello with new required fields still gets a named refusal.

### The wire form is a contract

A response is not the serde form of `Reply`. The envelope is its own thing,
in `wire/response.rs`. `Ok(Reply::Json(v))` is a `ResponseJson` frame with
`{"ok": v}`. `Err(message)` is a `ResponseJson` frame with
`{"err": "message"}`. `Ok(Reply::Bytes(b))` is a `ResponseBytes` frame
with the bytes as they are: no base64, no JSON. `encode_response` and
`decode_response` are the only way to cross it, and the doc comments on
`Reply` and `Response` in `request/mod.rs` now say so.

The golden tests in `wire/tests.rs` pin the exact bytes of the header, the
kind values, the limits, the JSON text of the hello and both replies, a
`Request`, and both envelopes. They also pin the pipe name and the socket
path. A change to any of them needs a `PROTO_VERSION` bump, and the failing
golden test is the reminder.

### The endpoint

`Endpoint::for_profile(identifier, data_dir)` picks the name for the OS.
Both forms are computed on every OS and unit-tested everywhere.

- Windows: the pipe `\\.\pipe\<identifier>.skeind.<h>`. `<h>` is 16
  lowercase hex digits of FNV-1a 64 over the data dir path. The hash is
  hand written, not `DefaultHasher`, so the daemon and every client always
  agree. It keeps two data dirs with one profile apart, and two Windows
  users apart.
- Unix: the socket `<data_dir>/run/skeind.sock`.

### Permissions

Authentication is filesystem permissions (D7). There is no token.

- Windows. Every pipe instance is created with a protected DACL that has
  one ACE: full access for the current user's SID, and nothing else. The
  owner is set explicitly to that SID, because an elevated administrator's
  token can default the owner to the Administrators group, which would fail
  the client's own check. The first instance is created with
  `first_pipe_instance`, so a squatter's pipe of the same name is never
  adopted: a second `skeind` fails to bind. Remote clients are rejected.
  After opening, the client reads the pipe's owner and refuses unless it is
  the current user (`ConnectError::NotOwner`), so a squatter never
  receives a request.
- Unix. `run/` is created with mode 0700, and its mode is fixed if it
  exists. Only a directory named `run` is ever created or tightened. Any
  other parent of the socket is refused (`InvalidInput`). The socket is set to 0600 after bind. A stale socket file is
  removed, but not when something still listens on it (another `skeind`
  owns it, `AddrInUse`) and not when the path is not a socket at all. The
  client does no owner check here: the socket sits in a 0700 directory its
  user owns. No `unsafe`.

The tests: `skein-pipe/src/tests.rs` and `transport/tests/perms.rs` read
the DACL back on Windows (protected, one allow ACE, the user's SID, every
instance including those made after a client came and went, the first
instance exclusive, a default-security pipe differs) and the client's owner
check. On Unix, `perms.rs` asserts the 0700 and 0600 modes, the tightening
of a 0755 `run/`, the stale file and the two refusals.

### The request path and its limits

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Connection task
    participant W as Writer task
    participant D as Dispatcher
    C->>S: 1 connect to the pipe or socket
    C->>S: 2 Hello frame with protoVersion
    alt versions match
        S-->>C: 3 HelloReply ok, build and instanceId
        C->>S: 4 Request frame on channel N
        S->>D: 5 handler.request, no stream
        D-->>S: 6 Response
        S->>W: 7 encoded response
        W-->>C: 8 ResponseJson or ResponseBytes on channel N
    else versions differ
        S-->>C: 3x HelloReply refused, names both versions
        Note over S,C: 3y the daemon closes the connection
    end
```

Figure 6: connect, hello and one request through the socket. Renders
section "Slice 6 as built (#795)"; the text is authoritative
(non-normative).

1. The client opens the pipe or the socket. On Windows it checks the
   pipe's owner first.
2. It sends the hello. It waits at most 5 seconds for the reply, and the
   daemon waits at most 5 seconds for the hello.
3. On a match the daemon answers `ok` with its build and instance id. The
   daemon reads only `protoVersion` first, then the full hello.
   - 3x. On a mismatch it answers `refused`, naming both versions.
   - 3y. It then closes. The client reports `ConnectError::VersionMismatch`
     with both versions and the message.
4. The client sends a `Request` frame. The channel is its request id, and a
   pending map waits for the answer.
5. The connection task decodes the request and calls
   `handler.request(request, None)` in its read loop, which reaches the
   dispatcher. The call is made there, not in a spawned task, so requests
   reach the handler in arrival order. It then spawns one task to await the
   answer.
6. The dispatcher returns a `Response`.
7. The spawned task encodes it with `encode_response` and hands it to the
   connection's one writer.
8. The writer writes the frame whole, on the request's channel, so frames
   never interleave. The client's one reader finds the pending entry by
   channel and completes the call.

What holds today:

- One task per request awaits the answer, so a slow request does not hold
  up a fast one. Many clients may be connected at once.
- Order. Requests on one connection reach the handler in the order they
  arrived. Completion order is not guaranteed, and responses are matched by
  channel.
- At most 256 requests per connection are in flight (`MAX_IN_FLIGHT`). The
  outgoing queue held 256 too in slice 6; since slice 7 the request's
  permit travels with its response instead. A client at the cap is not read until one
  of its requests finishes, so its next request waits unread in the OS
  buffer. Nothing is refused or dropped.
- One writer per connection. A response too long for one frame becomes an
  error response.
- A protocol error closes that connection only: an unknown kind, an
  over-long length, a first frame that is not a hello, a frame after the
  hello that is not a request (since slice 7: not one of `Request`,
  `RequestNow`, `Subscribe` or `StreamClose`), or a frame on channel 0. Bad JSON in a
  request is not one. It is answered with an error on its channel and the
  connection stays.
- When the connection drops, every pending and later `request` on the
  client resolves to `Err("daemon connection closed")`. It does not hang.
- A request that needs a stream, and `request_now`, answered an error in
  slice 6, with a pointer to #796. Done in slice 7, see below.

### Decision: how the client crate names the stream types

Slice 5 left this open. The answer is that it does not name them.
`skein-client` has its own request API (`Client::request(Request)`) and
knows nothing of `ClientStream`, `PtyEvent`, `ClaudeEvent` or
`OpencodeEvent`. The adapter that implements `DaemonLink` over a `Client`
lives in the app (`SocketLink`), the one crate that sees both. When #796
adds streams, the stream event types move to `skein-proto` with it, and the
client crate gets a typed receive path built on them. Done in slice 7: the
types moved, and the client hands out raw `StreamItem`s that the app
decodes (see below).

### Left for later

- #796: the event stream and PTY channels over the socket, streaming
  requests and `request_now`. Done in slice 7, see "Slice 7 as built
  (#796)".
- #797: daemon-to-client requests (the design verbs, `files.dirty`, the
  capture), routed by the capabilities recorded at hello. Done in slice 8,
  see "Slice 8 as built (#797)".
- #798: the lock file, a stop request and daemon logging. Done in slice 9,
  see "Slice 9 as built (#798)". The limits listed here are closed there:
  the lock guards the data dir, SIGTERM and the other signals run the exit
  flush, and the connection writers are bounded on close.
- #799: the tray helper. Done in slice 10, see "Slice 10 as built (#799)".
- #800: the app starting `skeind` and the cutover. Done in slice 11, see
  "Slice 11 as built (#800)"; the `SocketLink` was unused until then. Known
  limits: the pipe name hashes the data dir string
  as given, so the app and `skeind` must pass the identical spelling (case,
  trailing separator). On Windows another local process could create the
  pipe name first, which `skeind` reports as "another skeind" and the
  client refuses through its owner check. A very long user name can push
  `<data_dir>/run/skeind.sock` past the unix socket path limit (104 bytes on
  macOS, 108 on Linux), which now fails with a message naming the path.

### Not verified on Windows

The Windows side was built and tested. `skein-proto`, `skein-pipe` and
`skein-client` type-check for Linux and macOS targets. The `skein-daemon`
Unix listener and every `#[cfg(unix)]` test were written but never compiled
or run, because the build machine has no C cross-compiler for the daemon's
dependencies. They need a run on macOS or in CI before they can be relied
on.

## Slice 7 as built (#796)

The socket now carries per-call streams (PTY output and the others), the
broadcast event subscription and synchronous requests. The app still runs
its daemon in process (as built then; since #800 the socket is the only
path, see "Slice 11 as built (#800)").

- Wire, in `skein-proto`. `wire/frame.rs` has the seven new kinds.
  `wire/stream.rs` has `Request::stream_kind()`, `Subscribe`, `StreamItem`
  and the codecs (`encode_pty_event`, `encode_json_item` and their
  inverses). `streams.rs` holds the stream item types. `PROTO_VERSION` is 2 (at this slice; 5 since #800).
- Daemon, in `skein-daemon` `transport/`. `outgoing.rs` is the one queue
  and writer of a connection. `streams.rs` is the channel table and the
  socket `StreamSink`. `events.rs` is the subscription. `connection.rs`
  routes the new frames. In `event_seq.rs`, `SeqEventSink` gained
  subscribers: the `EventSubscriber` trait, `subscribe_live` and
  `unsubscribe`.
- Client, in `skein-client`. `request_stream` and its blocking form,
  `request_ordered` and `request_now_blocking`, `subscribe`, and
  `closed()` for a reconnecting layer. `reader.rs` routes frames by
  channel, `state.rs` holds the pending requests and open streams.
- App. `SocketLink` carries streams and `request_now`; a forwarder task
  (`socket_link/forward.rs`) decodes each item and hands it to the
  command's sink. `socket_events.rs` (`subscribe_into`) replays and
  forwards events into the app's event sink.
- `skeind`. `run.rs` passes the daemon's `SeqEventSink` to `attach`, so the
  hello's instance id and the subscriptions are the sink's own. `HelloInfo`
  now has only `build`. `DroppedEvents` stays as the in-process sink
  under the `SeqEventSink`.

### The new frames

| Kind | Byte | Direction | Payload | Channel |
| --- | --- | --- | --- | --- |
| `RequestNow` | `0x20` | client to daemon | JSON `Request` | the client's request id |
| `StreamJson` | `0x21` | daemon to client | one stream item, JSON | the id of the request that opened the stream |
| `StreamBytes` | `0x22` | daemon to client | one stream item, raw bytes | same |
| `StreamEnd` | `0x23` | daemon to client | empty | same |
| `StreamClose` | `0x24` | client to daemon | empty | the stream's id |
| `Subscribe` | `0x30` | client to daemon | JSON `{instanceId, since}` | a fresh request id |
| `Event` | `0x31` | daemon to client | JSON `LoggedEvent` | the subscribe's id |

`PROTO_VERSION` is 2 (at this slice; 5 since #800). The golden tests in `wire/tests.rs` and
`wire/tests_stream.rs` pin the new kind bytes and payloads. A frame is
valid only after the hello, on a non-zero channel. From the client the
daemon accepts `Request`, `RequestNow`, `Subscribe` and `StreamClose`.

### Streams

A request opens a stream when `Request::stream_kind()` says so. Six
requests do:

| Request | Stream kind | Items |
| --- | --- | --- |
| runner `EnsureRunning` | `Pty` | `PtyEvent` |
| harness events `ClaudeAttach` | `Claude` | `ClaudeEvent` |
| harness events `OpencodeAttach` | `Opencode` | `OpencodeEvent` |
| git `WatchStart` | `Unit` | `()` |
| git `HeadWatchStart` | `Unit` | `()` |
| design `WatchStart` | `Unit` | `()` |

The stream uses the request's own channel, whether the request came as a
`Request` or a `RequestNow`. Items may arrive before the response. The
client registers the stream before it writes the request, so none is
unrouted.

- PTY output is a `StreamBytes` frame whose payload is the chunk's bytes:
  no base64 and no JSON. Every other item is a `StreamJson` frame. For a PTY
  that means `Exit` and `Grid` are JSON, and `Data` is bytes. A `Unit` item
  is JSON `null`.
- Exactly one `StreamEnd` ends a stream, and it is the last STREAM frame on
  the channel: nothing follows it from the sink. The daemon sends it when it
  drops the sink, or at once when the client sends `StreamClose`. The
  request's own response is independent of the stream: it may arrive before
  or after the items, and before or after the `StreamEnd`.
- The client closes a stream by sending `StreamClose`, which it does when its
  `StreamReceiver` is dropped before the end. Frames that arrive for it
  before the `StreamEnd` are dropped.
- The channel id is held until `StreamEnd`, on both sides. The client keeps
  the id reserved until both the response and the `StreamEnd` have arrived,
  and does not reuse an id that an open stream holds. The daemon answers an
  error to a request on a channel that already has a stream or a
  subscription (and sends no `StreamEnd`, which belongs to the stream that
  owns the channel).
- A stream-opening request refused by the connection itself (malformed JSON,
  or its channel already has a stream) gets an error response and no
  `StreamEnd` of its own.
- An error response from the handler does not skip the end. The handler
  drops the sink, so the stream still gets its one `StreamEnd`; when it
  refuses and drops its sink first, the `StreamEnd` precedes the error
  response.
- An item over `MAX_FRAME_LEN` is refused to its sender, not written.

The stream item types moved to `skein-proto` (`streams.rs`), as slice 6
decided: `PtyEvent`, `ClaudeEvent`, `OpencodeEvent`, and with them
`BackgroundKind` and `OutcomeStatus`. `skein-daemon` re-exports them at
the old paths. `skein-harness` now depends on `skein-proto`, because its
background-task code uses those two types. The client hands out raw
`StreamItem`s and never names the typed events; the app decodes them.

### Synchronous requests

A `RequestNow` frame is run in the read loop, and its response is queued
before the next frame is read. A keystroke and a resize sent one after the
other therefore reach the PTY in that order, which a plain `Request`
(handed over in order, completed in any order) does not promise.

The client has `request_ordered` (async) and `request_now_blocking`, which
parks the calling thread and answers `Err("daemon did not answer in time")`
after its timeout. `SocketLink::request_now` calls the blocking form with
`SYNC_TIMEOUT`, 10 seconds, so a sync Tauri command blocks its thread for
at most that long. It must not be called from async code.

### The event subscription

The client sends `Subscribe {instanceId, since}` on a fresh channel. The
daemon calls `SeqEventSink::subscribe_live`, which takes the replay and
registers the subscriber under one hold of the sink's state lock. The
subscriber's floor is the replay's `seq`. An event is delivered live only
if its seq is above the floor. That closes a race: an event stamped before
the subscription but delivered after it has a seq at or below the floor,
and is in the replay, so it is skipped live and not sent twice.

- The answer is `ResponseJson` `{"ok": <Replay>}`: `Events` (the events
  after `since`, and the daemon's `seq`) or `Gap`. A `Gap` is answered when
  the instance id is another daemon's, `since` is older than the log, or
  `since` is ahead of the daemon.
- A `Gap` still goes live. The subscriber is registered with the daemon's
  current seq as its floor. The client then re-reads its snapshots; the
  rooms load returns the seq its rooms are valid at, and the client drops
  events at or below it.
- Events kept out of the log (`harness-action`) are never in a replay. They
  arrive live only. The exception: one stamped before the subscription and
  delivered after it is neither replayed nor sent live. The client's
  backfill from sqlite covers it, which is why these events are unlogged in
  the first place.
- The response frame is written before the first `Event` frame. The sink
  starts delivering when the subscriber registers, so the subscriber is
  `Buffering` until the response is queued, then flushes what waited and
  switches to `Open`, under one lock.
- One subscription per connection. A second `Subscribe` is answered with an
  error and a `StreamEnd`, as is a malformed one.
- `StreamClose` on the subscription's channel unsubscribes and ends it with
  one `StreamEnd`.
- An event over `MAX_FRAME_LEN` is logged and not sent to the client.
- The subscription does not replace the in-process path: the sink still
  hands every event to the real `EventSink` first.

### The outgoing queue and a slow client

A connection has one queue and one writer task. The guarantees are
statements about order: a subscription's response before its first event,
`StreamEnd` the last stream frame on its channel, items in the order they were sent. Two
queues drained by a `select!` could not keep them, so there is one.

- The permit of a request travels with its queued response and is released
  when the writer has written it. At most `MAX_IN_FLIGHT` (256) responses
  are unanswered or unwritten, so responses cannot flood the queue. A frame
  is read first and a permit awaited only for `Request`, `RequestNow` and
  `Subscribe`, so one frame may be held while a client at the cap waits;
  `StreamClose` needs no permit and is processed as soon as it is read.
- Stream items, events and `StreamEnd` are queued without ever waiting. A
  PTY reader thread, the watcher and the event sink must not block on a
  client. The bytes queued and not yet written are counted.
- Past `MAX_STREAM_BACKLOG`, 64 MiB, the connection is marked dead and
  closed. The client sees the connection end and reconnects. It then gets a
  gap on subscribe and a redraw on a PTY attach.

### Disconnect

When a connection ends, every sink goes dead and the subscriber is removed
from the `SeqEventSink`. Later sends from a sink fail. When the client only
half-closed, its answered-but-unwritten responses get `DRAIN_TIMEOUT`
(30 s) to drain; then the writer is aborted and the connection task
returns. A PTY keeps running,
because only a stop ends it. For #800: nothing tells the `HarnessRunner`
that the view is gone. It still counts the view as attached until a
detach or the next `ensure_running`, so the cutover has to detach on a
disconnect or on reconnect.

### The flows

```mermaid
sequenceDiagram
    participant C as Client
    participant S as Connection task
    participant E as SeqEventSink
    participant D as Dispatcher
    C->>S: 1 connect and Hello
    S-->>C: 2 HelloReply ok with instanceId
    C->>S: 3 Subscribe on channel A with instanceId and since
    S->>E: 4 subscribe_live, replay and register under one lock
    E-->>S: 5 Replay
    alt events
        S-->>C: 6 response Events, then the buffered events
    else gap
        S-->>C: 6x response Gap
        C->>S: 6y Request rooms load, answered with its seq
    end
    E->>S: 7 a live event
    S-->>C: 7 Event frame on channel A
    C->>S: 8 Request EnsureRunning on channel B
    S->>D: 9 handler.request with a Pty stream
    D-->>S: 10 Response with the attach id
    S-->>C: 10 response on channel B
    D-->>S: 11 PTY output
    S-->>C: 11 StreamBytes on channel B
    C->>S: 12 RequestNow Pty Write on channel C
    S-->>C: 13 response on channel C
    D-->>S: 14 echo of the write
    S-->>C: 14 StreamBytes on channel B
    C->>S: 15 StreamClose on channel B
    S-->>C: 16 StreamEnd on channel B
```

Figure 7: an event subscription and a PTY stream on one connection.
Renders section "Slice 7 as built (#796)"; the text is authoritative
(non-normative).

1. The client connects and sends the hello.
2. The daemon answers `ok` with its instance id, which is the sink's.
3. The client sends `Subscribe` with the instance id it knows and the last
   seq it saw.
4. The connection task calls `subscribe_live`. The replay and the
   registration happen under one lock.
5. The sink returns the `Replay` and the subscription id.
6. The response is written first. With `Events`, the events that arrived
   meanwhile follow it, in order.
   - 6x. With `Gap` nothing is replayed.
   - 6y. The client re-reads its snapshots. The rooms load answers with the
     seq its rooms are valid at.
7. From here each event above the floor is an `Event` frame on channel A.
8. The client sends `EnsureRunning` as a `Request` on channel B.
9. The connection task opens a `Pty` stream on channel B and passes it to
   the handler with the request.
10. The response carries the attach id. Output may arrive before it.
11. PTY output is a `StreamBytes` frame on channel B.
12. The client sends a PTY write as a `RequestNow` on channel C. The daemon
    runs it in the read loop before it reads the next frame.
13. Its response is on channel C.
14. The terminal echoes the input, as a `StreamBytes` frame on channel B.
15. The client sends `StreamClose` on channel B.
16. The daemon answers with the one `StreamEnd`, and channel B is free.

### Keystroke echo latency

Measured by the ignored test `keystroke_echo_latency`
(`transport/tests/e2e_latency.rs`): the time from one `Pty` write of a
single character to its echo arriving on the PTY stream, for the same
shell PTY. "In process" is `InProcessLink::request_now` with a channel
sink, the path the app uses today. "Socket" is a `RequestNow` frame and
the client's stream receiver. Each figure is the range over three runs
of 300 samples, after 20 warm-up samples, in microseconds.

| Machine | Path | p50 | p95 |
| --- | --- | --- | --- |
| Windows 11, x64, named pipe | in process | 326 to 360 | 433 to 519 |
| Windows 11, x64, named pipe | socket | 582 to 724 | 751 to 1555 |
| macOS, arm64, unix socket | in process | 757 to 802 | 995 to 1050 |
| macOS, arm64, unix socket | socket | 1519 to 1577 | 1742 to 1856 |

The socket adds 0.26 to 0.36 ms at the median on Windows and 0.72 to
0.78 ms on macOS. The numbers are from debug builds on machines that were
also running other work, so they bound the cost and do not predict a
release build. There is no "before" for the socket path: it did not carry
PTY input or output before this slice. The in-process path is unchanged
by it.

### Left for later

- #797: daemon-to-client requests (the design verbs, `files.dirty`, the
  capture), routed by the capabilities recorded at hello. Done in slice 8,
  see "Slice 8 as built (#797)".
- #798: the lock file, a stop request and daemon logging. Done in slice 9,
  see "Slice 9 as built (#798)". A client that never reads while the
  daemon streams to it is closed once the stream backlog passes the cap,
  and the stuck writer is aborted with the connection. A client that
  never reads but receives only responses is limited by the 256 permits
  and never closed while the daemon runs; on shutdown its writer is
  aborted after the close timeout.
- #799: the tray helper. Done in slice 10, see "Slice 10 as built (#799)".
- #800: the cutover. The reconnect policy, the snapshot re-read on a gap,
  and the detach on disconnect. Done in slice 11, see "Slice 11 as built
  (#800)".
- #810: not part of this slice.

### Verified on

Windows and macOS. The whole gate ran on both: fmt, clippy and tests for
the workspace and for `app/src-tauri`, then tsc, vitest and biome. The
transport tests, the end-to-end tests among them, ran five times in a row
on each. On macOS that includes the Unix listener, the Unix shell
branches of the end-to-end tests and the socket permission tests. Linux
was not run; it shares the Unix code with macOS.

## Slice 8 as built (#797)

The daemon can now ask a client something over the socket, and it asks only
the clients that said at hello they can answer. The app still runs its daemon
in process (as built then; since #800 the app is a socket client).

### The new frames

`PROTO_VERSION` is 4 (at this slice; 5 since #800). Three frame kinds, in `skein-proto` `wire/frame.rs`:

- `ClientCall` (0x40), daemon to client. JSON. The channel is a call id the
  daemon allocates per peer, never 0.
- `ClientReplyJson` (0x41) and `ClientReplyBytes` (0x42), client to daemon, on
  the same channel. The payload is the response envelope of the other
  responses (`encode_client_reply`), so an error is the same `Err(message)`.
  A screenshot answers with bytes.

The payload of a call is `ClientCall` (`wire/client_call.rs`):

- `{"call":"agent","id":…,"kind":…,"args":…}` is a request the webview
  answers: a `design.*` verb or `files.dirty`. `id` is the daemon's
  agent-request id.
- `{"call":"capture","rect":{x,y,width,height},"scale":…}` is a screenshot of
  a rectangle of the webview, in CSS pixels. The answer is the PNG; the daemon
  reads its size from the PNG header (`png_size`) and does not trust a
  reported one.

`ClientCall::capability()` names the capability a client needs: `design.*` is
`design`, `files.dirty` is `filesDirty`, `capture` is `capture`. An agent kind
that no capability covers is refused before anything is sent.

### Who is asked

The `ClientRouter` (`skein-daemon` `client_router/`) holds two kinds of
client:

- The in-process client, the app's own webview through the `ClientRequests` and
  `WebviewCapture` seams. It counts as having every capability, and only
  while its seam says it is attached (a window exists).
- Socket peers. A connection registers itself after its hello with the
  hello's kind and capabilities, and the router keeps the peers in connection
  order. Dropping the `PeerHandle` removes the peer.

A client never sees a call it did not declare. A tray (no capabilities) is
never asked a webview question.

| Request | Capability | Who is asked | How the answers combine |
| --- | --- | --- | --- |
| `design.*` | `design` | every capable client at once | the first success wins; if all fail, the one client's own error, else the refusal of the client that refused, else every failure labelled |
| `files.dirty` | `filesDirty` | every capable client at once | all must answer. Any dirty buffer, error, timeout or disconnect refuses the close; the dirty lists are merged |
| capture | `capture` | the one client that answered `design.capture_target` (see below) | its PNG, or its failure; no other client is tried |

The mutating design verbs (`open_design_entry`, `set_design_device`,
`invoke_element`, `show_element`) reach every capable client, so each client's
preview applies them; only the first answer is returned to the agent.

With no capable client the verbs refuse `no_client`, as before. The one
exception is `files.dirty`: with no client that can hold buffers nothing can
be unsaved, so the close goes ahead.

`spawn_without_client` (what `create_room` and `open_harness` ask) counts a
client that can mount views: the attached in-process client, or a socket peer
of kind `app`. A tray or a CLI does not count, so the daemon still starts the
harness itself.

### Two deviations from "The protocol"

"The protocol" says the daemon asks the clients that declared a capability
and takes the first answer. That holds for the design verbs. Two requests
differ, decided on 2026-12-04.

- `files.dirty` needs every answer. A first "clean" answer could let a close
  discard unsaved edits that only another client holds in memory. So every
  Files-capable client must answer, and a dirty buffer, a failure, a timeout
  or a disconnect refuses the close. It is the veto pattern of an OS
  shutdown: an unanswered question is never a yes.
- The screenshot is captured from the client that answered
  `design.capture_target`, and from no other. That ask is first-success across
  the capable clients and now also names who answered (`Responder::Local` or
  `Responder::Peer(id)`, `request_frontend_from`); the rectangle and the pixel
  ratio belong to that client's webview, so applying them to another client's
  would shoot the wrong pixels. `ClientRouter::capture_from` captures from
  exactly that responder, one call with the 3 s peer limit, and fails as
  unavailable when it has gone, was never able to capture, or (the in-process
  client) is no longer attached. It never falls back to another client.
  The older order, the in-process client first and then the peers in
  connection order with a fall to the next on failure (`WebviewCapture` for
  `ClientRouter`, which also continues to the peers when the local capture
  fails later through its `done`), no longer has a caller in the daemon; it
  stays as the router's `WebviewCapture` implementation.

Failures a client reports about itself (no window, "this client does not
answer calls", "the client dropped the call") are unavailability, like a
timeout, not refusals. The three phrases are constants in `skein-proto`
(`CLIENT_NO_WINDOW`, `CLIENT_NOT_ANSWERING`, `CLIENT_DROPPED_CALL`) used by
the client and by the daemon's `is_unavailable`.

A `ClientReply` frame shares the connection's read loop with requests, so at
the 256-in-flight cap a reply can queue behind requests and be delayed past the
call's timeout. A `files.dirty` question that times out that way refuses the
close, as any unanswered question does.

### Disconnect

When a peer's connection closes, its handle drops. Every call still waiting on
it fails at once with "the client disconnected", so a design verb falls to the
next client and a `files.dirty` refuses. A client that stays connected but
never answers is bounded by the caller's timeout (5 s for `files.dirty`),
and the call's pending entry is removed when the wait ends or is dropped. A
reply for a channel nothing waits on, or one that does not decode, is logged
and ignored; the connection stays.

### The client side

`skein-client` has `take_calls` (`calls.rs`): the client takes a
`CallReceiver` once and answers each `IncomingCall` with `reply`. An
`IncomingCall` dropped without an answer replies "the client dropped the
call", so the daemon never waits on it. A call that arrives when nobody took
the receiver, or after it was dropped, is answered with an error.

In the app (`socket_calls.rs`), when the app is a socket client (#800), it
connects with `app_hello()`: kind `app` and the capabilities `design`,
`capture` and `filesDirty`. It emits an `Agent` call to the webview as the
usual `skein://agent-request` and answers it when the webview calls
`agent_request_complete`. A `Capture` is answered with the PNG of the native
capture. (Unused until #800; since then the app's production path.)

### The transport touch

Slice 9 (#798) works on the transport in parallel, so this slice kept to it
lightly. The new code is `transport/client_calls.rs` (`ConnectionSender`, the
`PeerSender` that queues a `ClientCall` on the connection's outbox, and
`handle_reply`). `connection.rs` changed by a few lines: it registers the peer
after the hello, has an arm for the two reply kinds, and drops the handle at
teardown. `SocketServer::with_clients` in `listener.rs` hands the server the
router, and `skeind` `run.rs` passes `Daemon.clients`. A server with no router
ignores replies. In `skeind`, `seams.rs`'s `NoClient` and `NoCapture` now mean
"no in-process client"; the router serves the socket clients.

### The flow

```mermaid
sequenceDiagram
    participant V as Verb
    participant R as ClientRouter
    participant W as In-process webview
    participant A as Socket app client
    participant T as Socket tray
    V->>R: 1 ask design.state
    R->>R: 2 pick the capable clients, skip the tray
    par in-process leg
        R->>W: 3a skein://agent-request
        W-->>R: 4a agent_request_complete
    and socket leg
        R->>A: 3b ClientCall agent on channel N
        A-->>R: 4b ClientReplyJson on channel N
    end
    R-->>V: 5 first success wins
    V->>R: 6 ask files.dirty
    R->>W: 7a agent request
    R->>A: 7b ClientCall agent on channel M
    W-->>R: 8a dirty, none
    A-->>R: 8b dirty, one file
    R-->>V: 9 every answer in, merged, close refused
    Note over R,T: the tray declared no capability, so it is never sent a call
    Note over R,A: if A disconnects first, its call fails at once and the close is refused
```

Figure 9: the router asking the clients that can answer, and combining the
answers. Renders section "Slice 8 as built (#797)"; the text is authoritative
(non-normative).

1. A verb asks the router for a request kind, for example a `design.state` of
   the room's design harness.
2. The router maps the kind to a capability and takes the capable clients:
   the in-process client when attached, then the peers that announced it.
   The tray announced nothing, so it is skipped.
3. It asks them all at once. 3a: the in-process client gets the usual
   `skein://agent-request`. 3b: a socket client gets a `ClientCall` frame on a
   channel the daemon allocated.
4. 4a: the webview answers with `agent_request_complete`. 4b: the socket
   client answers with a `ClientReplyJson` on the same channel.
5. For a design verb the first success is the answer; the other legs are
   dropped and their pending entries removed.
6. Later, a close of a room with a Files harness asks `files.dirty`.
7. The same two legs are sent, to every client that declared `filesDirty`.
8. Each client answers with the harnesses that hold unsaved buffers.
9. The close waits for every answer, merges the lists and refuses with
   `unsaved_files` if any is not empty. A leg that fails, times out or
   disconnects refuses it too, as the last note says.

### Left for later

- #869: a client keeps its unsaved buffers when a harness is closed from
  another client. Closes done by a person never ask the other clients, so
  today a Files harness closed in one client does not ask the others about
  their buffers.
- #799: the tray helper. It connects with kind `tray` and no
  capabilities. Done in slice 10, see "Slice 10 as built (#799)".
- #800: the cutover. The app connects as a socket client with `app_hello()`
  and the app side of this slice starts to run. Done in slice 11.

### Verified on

Windows: `cargo test --workspace` is green, among it the six end-to-end socket
tests in `transport/tests/client_calls.rs` (a design client answers, a tray
is never called, a `files.dirty` client is not asked a design question,
`files.dirty` collects every answer and one error fails all, a disconnect
mid-call fails the ask promptly, and a capture client answers with a PNG).

macOS: pending.

## Slice 9 as built (#798)

The daemon now owns its data dir, can be asked to stop, stops cleanly and
logs to its own file. `PROTO_VERSION` went to 3 here (4 since #797, 5
since #800).

### The lock

`skeind` takes an exclusive OS file lock on `<data_dir>/skeind.lock`
(`instance_lock.rs`). It does this first: before the log opens, before the
socket claim and before sqlite opens. Taking the lock never blocks. The OS
releases the lock when the process dies, so the lock of a crashed daemon
needs no cleanup, and the file is never deleted.

A stopping daemon closes its socket while it still ends its harness trees,
and keeps the lock until it exits. A client that sees the socket gone starts
the next daemon inside that gap, so `skeind` waits for a held lock
(`crates/skeind/src/lock_wait.rs`, #1090):

- It asks whether a daemon serves the profile's endpoint. If one does, it is
  refused at once.
- If nothing is listening (on Windows also: every pipe instance is busy, which
  is what a closing daemon looks like), it tries the lock again every 100 ms.
- After 20 s it gives up and says so. That is below the app's 30 s start
  timeout.

A daemon that had to wait logs how long, once its log is open.

`skeind.pid` beside it holds the pid of the owner. It is best effort and
only feeds the refusal message, because on Windows a locked file cannot be
read through another handle. A missing or unparseable pid file leaves the
pid out of the message. The refusal reads:

```text
another Skein daemon is already running on <data_dir> (pid N); two daemons on one skein.db would overwrite each other's rooms
```

After a wait that ran out, `; it did not let go within 20 s` follows.

A refused daemon has not opened the log yet, so the message goes to stderr
only and the exit code is non-zero.

### Decision: embedded mode and skeind share the lock

Until the cutover (#800) the app's embedded daemon takes the same lock in
`setup/embed.rs`, before it opens `skein.db`. An app and a `skeind` on one
data dir therefore refuse each other instead of overwriting each other's
rooms. Today's app is unaffected unless a `skeind` already holds its data
dir. In that case the app fails at startup with the lock message, through
setup's error path and with no dialog. #800 removes the embedded acquire
when the app stops embedding the daemon.

As built in #800: the embedded acquire is gone with `setup/embed.rs`. Only
`skeind` takes `<data_dir>/skeind.lock` now (`crates/skeind/src/run.rs`),
and the app takes none. The tray helper has its own
`<data_dir>/skein-tray.lock`, only so that one icon shows.

### The stop request

The `daemon` request group has two commands. Both carry no fields.

| Command | JSON | Reply |
| --- | --- | --- |
| `status` | `{"type":"status"}` | `DaemonStatus` |
| `stop` | `{"type":"stop"}` | `DaemonStatus`, or an error |

`DaemonStatus` is `pid` and `running`. Each `RunningHarness` in `running`
has `harnessId`, `roomId`, `roomName`, `harnessName` and `kind`. It lists
the harnesses whose process has not exited, in room order and then harness
order. A harness missing from the store goes last with empty names.

`stop` takes the snapshot first, so the reply names what the stop is about
to end, then asks the process to stop. The stopping itself is the process's
own shutdown path. An embedded daemon refused `stop` with an error, because
nobody listens for it: only `skeind` calls `Lifecycle::listen` (as built
then; since #800 no embedded daemon remains, so every daemon honours
`stop`). `status` is what the tray helper (#799) reads for its count.
`PROTO_VERSION` went from 2 to 3 for the new group.

### Shutdown

Three things start it, and all end in the same sequence:

- A `stop` request.
- On Unix: SIGTERM, SIGINT and SIGHUP.
- On Windows: Ctrl+C, Ctrl+Break, console close, logoff and system
  shutdown.

The signal handlers are installed right after the log opens, before the
daemon is built, so a signal during startup is queued and runs this same
clean shutdown at the wait. They stay alive until `run` returns, so a second
signal during the shutdown is ignored on every OS. Windows gives a console close about 5 s in total, which is why the
rooms are flushed first and every later step is bounded.

Two things then run at the same time.

The daemon thread (`Daemon::shutdown`), in this order:

1. The runner refuses new starts: `ensure_running` answers `shutting_down`
   and the reconcile starts nothing. This is never undone. A start that
   raced it is not lost: the check runs under the harness's spawn gate,
   `stop_all` also stops every harness that has a gate (and so waits for a
   spawn in flight), and the spawn re-checks the flag after inserting and
   stops its own process.
2. The rooms are flushed.
3. Every harness process tree is stopped, with its sidecar and adapters.
   Stopping itself writes no stored record (`desiredRun`, `launch` and
   `sessionId` stay), so the next start resumes the same harnesses. A
   spawn that was in flight may still write back the session id it made,
   as any spawn does, and the second flush persists it.
4. The sidecars are stopped.
5. The rooms are flushed again.

The socket server (`serve_until`): it stops accepting and releases the
endpoint, which removes a Unix socket file. It tells every connection to
close. A connection stops reading and lets its in-flight requests answer
and its queue flush, which delivers the reply to a `stop`. The budget is
`SHUTDOWN_FLUSH_TIMEOUT`, 2 s from the start of the close. A connection
writer that has its queue finished gets `WRITER_CLOSE_TIMEOUT`, 5 s, but
never longer than the shutdown deadline, and is aborted when that runs
out. The server itself waits 2.5 s (the 2 s and 500 ms) for the
connections to end, then logs a warning and goes on.

The process exits 0. It exits non-zero when the last room flush failed or
the signal handlers could not be installed (that is a startup error: nothing
has been built yet). The lock is released last, after the log guard drops.

### Running with no client

`skeind` starts the open rooms' harnesses itself, at daemon start, with no
client. A client that disconnects only detaches its view; the PTYs keep
running. On a fresh data dir there is nothing to start. Since #785 there is
no boot preparation: the store normalises records on its first fill (see
"Boot preparation removed (#785)" in `skeind-p2-design.md`), and every
successful load, including one that returns no rooms (#956), pokes the
runner's worker, so a room created after an empty boot is started by the
worker without waiting for a client's load.

### Logging

`--log-dir` is a required argument, like the other three. `skeind` writes
`skeind.log.YYYY-MM-DD` in it, rotated daily, and to stderr. `RUST_LOG`
overrides the default `info` filter. Logging starts after the lock, so a
refused daemon writes only to stderr and never opens the running daemon's
log. The file name differs from the app's `skein.log.*`, so neither process
holds a file the other rotates.

### The flows

```mermaid
sequenceDiagram
    participant A as skeind
    participant B as Second skeind
    participant C as Client
    participant O as OS
    A->>A: 1 take skeind.lock
    A->>A: 2 open the log
    A->>A: 3 claim the socket
    A->>A: 4 build the daemon
    A->>A: 5 serve, then start the rooms
    B->>B: 6 try skeind.lock, held
    B->>A: 7 connect to the socket
    alt A is serving
        B-->>B: 8 refused, message on stderr, exit
    else nobody serving
        B->>B: 9 wait 100 ms, back to 6, up to 20 s
    end
    C->>A: 10 request stop
    A-->>C: 11 status snapshot, queued first
    A->>A: 12 refuse new starts, flush rooms
    A->>A: 13 stop every harness tree and sidecar
    A->>A: 14 flush rooms again
    A->>C: 15 flush and close connections within 2 s
    A->>O: 16 exit 0, lock released
```

Figure 8: start, a second daemon refused or waiting, and a stop request.
Renders section "Slice 9 as built (#798)" and
`crates/skeind/src/lock_wait.rs` (#1090); the text is authoritative
(non-normative).

1. The lock comes first, before anything else touches the data dir.
2. The log opens only after the lock.
3. The socket is claimed before the database is opened.
4. The daemon is built.
5. The server serves and the rooms start.
6. A second daemon tries the same lock and finds it held.
7. It connects to the profile's socket to see whether the holder serves it.
8. A serving holder gets the second refused at once, and it exits; it never
   opens the log or claims the socket.
9. With nobody serving, the holder is still stopping (or starting): the second
   waits 100 ms and tries again from step 6. After 20 s it is refused.
10. A client sends `stop`. An OS signal takes the same path from step 12.
11. The reply with the snapshot is queued first.
12. New starts are refused and the rooms are flushed.
13. Every harness tree and sidecar is stopped, with no record changed.
14. The rooms are flushed again.
15. The server stops accepting and gives each connection 2 s to flush,
    which sends the reply, then closes it. Steps 12 to 14 and 15 run at
    the same time.
16. The process exits 0 and the OS releases the lock.

### Left for later

- #799: the tray helper reads `status` and sends `stop`. Done in slice 10,
  see "Slice 10 as built (#799)".
- #800: the app starting `skeind`, passing `--log-dir`, stop on quit and
  the update flow. It also removes the embedded lock in `setup/embed.rs`.
  Done in slice 11.
- The Windows console-close path has no automated test. The signal
  handlers and the bounded steps are written for it, but only a real
  console close exercises the 5 s limit.
- The harness stop is serial and has no overall deadline, so a hung spawn
  can hold a stop past the about 5 s Windows gives after a console close.
  The rooms are already flushed by then, and the job object still ends the
  children.

### Verified on

Windows: the full pre-commit gate. The console close, logoff and
shutdown events have no automated test; Ctrl+C was not sent by hand
either, so on Windows the clean stop is verified through the stop
request only.

macOS: fmt, clippy and every Rust test of the workspace and of
`app/src-tauri`, including the Unix-only tests (the SIGTERM stop and
the removed socket file). The frontend checks (tsc, vitest, biome) ran
there on the same change before the review fixes, which touched no
frontend file.

## Stop sequence as built (#798, #908)

Four callers reach one stop sequence in `skeind`.

```mermaid
sequenceDiagram
    participant T as Tray or app
    participant D as skeind dispatch
    participant R as skeind run
    participant S as shutdown
    participant C as Connections
    T->>D: 1 daemon stop request
    D->>R: 2 request_stop sets the watch value
    D-->>T: 3 status reply, queued
    R->>S: 4 select wakes, shutdown run
    S->>C: 5 announce daemon-stopping
    par 6 in parallel
        S->>S: 6a Daemon shutdown on a blocking thread
    and
        S->>C: 6b serve_until, flush up to 2 s, close
    end
    C-->>T: 7 event, reply, then the socket closes
    S->>S: 8 join, drop log guard and lock, exit 0
```

Figure 11: the stop sequence. Renders the steps below and
`crates/skeind/src/shutdown.rs`; the text is authoritative
(non-normative).

The callers:

- The tray: `Stop daemon` sends the `daemon` `stop` request with a 10 s
  reply timeout. The tray exits 0 when its socket closes.
- The app: `daemon_stop` calls `Supervisor::stop`. It sets `Stopped` first,
  sends `stop`, then waits for the socket to close and for the daemon to be
  unreachable, for at most 20 s.
- The updater and quit with `stopDaemonOnQuit` (`daemonReplace.ts`,
  `quitDaemon.ts`): they race the same stop against 25 s, and the install or
  quit goes ahead after a timeout.
- OS signals (`signals.rs`) enter at step 4.

The steps:

1. A client sends the `stop` request.
2. `dispatch/daemon.rs` takes the status snapshot, then
   `Lifecycle::request_stop` stores the reason in the watch value.
3. The snapshot reply is queued on the connection.
4. The `select!` in `run.rs` wakes, and `shutdown::run` starts.
5. `announce_stopping` queues `skein://daemon-stopping` on every subscribed
   connection, before the socket is told to close.
6. Two things run at the same time. `Daemon::shutdown` refuses new starts,
   flushes the rooms, ends each harness tree through `stop_all`, stops the
   sidecars and flushes again. The socket server stops accepting, gives each
   connection up to 2 s to flush, and closes it.
7. The client reads the reply and the event, then sees the socket close. The
   app's `stopping.rs` moves to `Stopped` on the event, so the close is not
   taken for a crash and nothing reconnects until an explicit start.
8. Both parts are joined, the log guard and `skeind.lock` are dropped, and
   the process exits 0 (1 if a room flush failed). Dropping the lock also
   removes `skeind.pid` if it still names this process (#908). A daemon that
   was killed leaves the file behind, so a reader must still check the pid.

### Logging must not fail the caller (#908)

Once the app quits, nothing reads the piped stderr of `skeind`
(`daemon_proc.rs` `spawn_watched`, #895). `skeind` logged to stderr and to
its file together. The failed stderr write made tracing-subscriber report an
internal error with `eprintln!`, which panics on a dead stderr.
`request_stop` logged before it set the stop flag, so the request was logged
and then lost, with no reply. Since #908 the stderr log writer of `skeind`
ignores write errors and the internal error report is off
(`crates/skeind/src/logging.rs`). The app and the tray helper log the same
way (`setup/logging.rs`, `crates/skein-tray/src/logging.rs`). `request_stop`
now sets the stop flag first and logs after. The rule: logging must not be
able to panic or block the caller, and a stop must not depend on it.

## Slice 10 as built (#799)

The tray helper exists as its own process. It is a client of `skeind`
that shows an icon, the number of running harnesses and a menu to open
Skein or stop the daemon. Nothing started it in this slice; since #800 the
app does (see "Slice 11 as built (#800)").

### What it is

The crate is `crates/skein-tray` and the binary is `skein-tray`. It
connects as `clientKind: tray` and declares no capabilities, so the daemon
never routes a client request to it. It depends on `skein-client` and
`skein-proto`. It does not depend on `skein-daemon` or on the app, so the
helper carries none of the engines.

The code has two halves. The library holds everything that decides
anything, and it is pure or close to it:

- `args`: the launch arguments, parsed by hand.
- `link`: the `<scheme>://open` link.
- `menu`: what the menu shows for a given state.
- `state`: how an update changes the state, and whether the menu has to be
  rebuilt.
- `session`: the socket side. It connects, polls and relays a stop. It has
  no GUI, so the end-to-end test drives it (see "The test").
- `logging`: `skein-tray.log.YYYY-MM-DD` in `--log-dir`, rotated daily,
  and stderr. `RUST_LOG` overrides the default `info` filter.

The binary adds a thin OS shell (`shell.rs` and `shell/`): the event loop,
the icon, the native menu items, and a thread that runs the session on its
own tokio runtime. No test creates it. On Windows the binary has no
console. On macOS it is an accessory app, with no Dock icon.

### Decision: the toolkit

Decided by Stefan, 2026-12-04. D4 proposed a windowless Tauri binary, "to
be confirmed in its slice". It is confirmed the other way.

**Decision.** `tray-icon` on the `tao` event loop. The helper is a plain
workspace binary: no webview, no Tauri runtime, and no `unsafe` in our
code.

**Reason.** A Tauri binary would pull the whole runtime and a webview
stack into a process that only draws an icon.

**Consequence.** The versions of `tray-icon` (0.28) and `tao` (0.38) are
the workspace lockfile's own. The app is outside the workspace and has its
own lockfile, which pins older ones (0.25 and 0.37), so the two drift
apart. The icon is the app's 32x32
PNG, embedded at build time from `app/src-tauri/icons`. That is a file
path, not a dependency.

### Arguments

`--identifier`, `--data-dir`, `--log-dir`, `--scheme`, `--label` and, since
#918, `--app-exe`. All six are required and none has a default, so the
helper never guesses which profile's daemon it belongs to. `--identifier`
and `--data-dir` name the endpoint, the same way `skeind` does. A value may
not be empty or given twice. `--scheme` must look like a URL scheme.
`--app-exe` is the absolute path of the app executable that starts the
helper (see "Open Skein").

The scheme and the label are arguments because the helper does not get them
from `skeind`: `skeind` is not told the build's display name, and although
it takes the deep-link scheme since #1093 (`--link-scheme`, for room links),
the protocol does not pass it on. Whoever starts the helper passes them.
That is the cutover (#800), where the app passes them.

### The menu

```text
Skein (local)                      greyed: the label
------------------------------
2 harnesses running                greyed: the count
Stop refused: <reason>             greyed, only while a notice is set
Open Skein
------------------------------
Stop Skein daemon  >
    Room one · Shell               greyed, one line per running harness
    Room two · Claude
    ------------------------------
    Stop daemon and 2 harnesses
```

The count line reads `Connecting…` until the first status, then
`No harnesses running`, `1 harness running` or `N harnesses running`. The
hover text is `<label>: <count line>`. With nothing running the submenu
holds only `Stop daemon`.

Decided by Stefan, 2026-12-04: Stop sits behind a submenu that lists the
running harnesses. This is the "a stop names the running harnesses first"
rule of D3. The user opens the submenu, sees what will end, and clicks
once more on the one item with a count in it. Two deliberate clicks, and
no dialog library in a helper that has no window.

### The count

The helper polls the `daemon` group's `status` every 3 s (`session::POLL`),
and once straight away on connect. It does not read the event stream, because no
event is guaranteed for every change of the running set. The menu is
rebuilt only when the state changed: an open menu would flicker or close on
a rebuild that showed nothing new.

### Stop

A click on `Stop daemon` sends the `stop` request. The reply names the
harnesses it is about to end. The helper logs their names and shows the
list in the menu. Then the daemon shuts down (slice 9), the socket closes,
and the helper exits.

There is no confirmation beyond the submenu. When the app is open, it hears
the daemon announce its stop (`skein://daemon-stopping`), goes to its
`Stopped` state, shows the daemon banner and does not reconnect until the
user starts the daemon (slice 11).

A daemon that refuses `stop` shows the refusal as a notice line, `Stop
refused: <reason>`, and the helper keeps running. (In this slice's own
tests the refusing daemon was the embedded one, which no longer exists
since #800.) A status never clears a notice: it stays until the user next
clicks `Open Skein` or `Stop daemon` (cleared before the action runs) or a
newer notice replaces it.

Every request has a 10 s timeout (`session::REQUEST_TIMEOUT`), so a daemon
that stops answering cannot block the session. A status that times out logs
a warning and shows `The Skein daemon is not answering` once, and polling
goes on. A stop that times out shows `Stop sent, but the daemon did not
answer`.

Exit codes:

- 0: the socket closed. This is the normal end, after a stop and also when
  the daemon dies.
- 1: the daemon could not be reached (it is not running, or the session
  thread could not start), or logging could not start.
- 2: bad arguments, printed on stderr.

### Open Skein

As first built (#799), `Open Skein` handed `<scheme>://open` to the OS
opener, which picked the app. That is the link the app already answers by
raising its window (#255). With several copies of the app sharing one
bundle identifier the OS could pick the wrong one (#918, below).

Since #918 `Open Skein` starts the app that started the helper, from
`--app-exe`, and never asks the OS who handles the scheme. The plan is the
pure module `launch.rs`. On macOS, when the path is
`<X>.app/Contents/MacOS/<bin>`, it runs `/usr/bin/open -a <X>.app
<scheme>://open`. Otherwise it runs `<app exe> <scheme>://open` directly: on
Windows and Linux the single-instance plugin forwards that argv to a
running app, which raises its window, and with no app running the app
starts. The link is only the payload; there is no fallback to the OS's
choice of handler. Nothing from `app/src-tauri` is linked. If the launch
fails, the helper logs a warning and shows `Could not open Skein: <reason>`
as a notice. Links opened from outside Skein still go through the OS's
choice of handler.

### Linux

The default backend is AppIndicator over GTK 3. If the icon cannot be
created, the helper logs a warning and runs without one until the socket
closes. The daemon works without the icon.

**No Linux desktop environment was tried in this slice, because none was
available, and the helper was not built on Linux.** The Linux code path is
the library's own default, read but not run.

The backend needs, to build, the GTK 3 and AppIndicator development
packages: `libgtk-3-dev` and `libappindicator3-dev` (or
`libayatana-appindicator3-dev`) on Debian and Ubuntu. To run, it needs the
matching libraries (GTK 3 and `libappindicator` or `libayatana-appindicator`)
and a desktop that hosts AppIndicator icons. This is from the `tray-icon`
README.

What the workflows already install for the Tauri app: `release.yml` and the
`clippy-tauri` and `build-app` jobs of `ci.yml` install `libgtk-3-dev` and
`libappindicator3-dev` (among others), so the helper's build needs
nothing new there. The `test` job of `ci.yml` runs
`cargo test --workspace` and `cargo clippy --workspace` on `ubuntu-22.04`
and used to install no system packages. With `skein-tray` in the workspace
it would fail to build, so this change adds the same install step to it
(the `clippy-tauri` package list). That step was not run.

### The test

`crates/skeind/tests/tray.rs` runs the helper's session against the real
`skeind` binary. One test starts a daemon with a running shell harness and
checks that the first update equals what the daemon reports, and that
dropping the command sender ends the session with `Closed` and nothing
after it. The other sends `Stop` and checks the reply, then `Closed`, and
that the daemon exits 0.

It lives in the `skeind` crate because only that crate's tests are given
the path of the built `skeind` binary, and its `tests/common` helpers
start it. The `skein-tray` crate holds the unit tests of the pure modules.

### The flows

```mermaid
sequenceDiagram
    participant U as User
    participant H as skein-tray
    participant D as skeind
    participant O as App launch
    participant A as Skein app
    H->>D: 1 connect, hello with clientKind tray and no capabilities
    D-->>H: 2 hello reply
    loop every 3 s
        H->>D: 3 request status
        D-->>H: 4 running harnesses
    end
    U->>H: 5 click Open Skein
    H->>O: 6 start the app named by app-exe with scheme://open
    O->>A: 7 raise the window
    U->>H: 8 click Stop daemon in the submenu
    H->>D: 9 request stop
    D-->>H: 10 reply with the running harnesses
    D->>D: 11 shut down, harnesses stopped
    D-->>H: 12 socket closes
    H->>H: 13 exit 0
```

Figure 10: the tray helper's life as a client of skeind. Renders section
"Slice 10 as built (#799)", and `crates/skein-tray/src/session.rs` and
`shell.rs`; the text is authoritative (non-normative).

1. The helper connects and says it is a `tray` client with no capabilities.
2. The daemon accepts the hello.
3. The first status is read at once, then every 3 s.
4. Each reply refreshes the count, and the menu changes only if it differs.
5. The user clicks `Open Skein`.
6. The helper starts the app named by `--app-exe` with `<scheme>://open`
   (since #918; at first it asked the OS to open the link).
7. The link reaches that app, which raises its window.
8. The user opens the submenu, which lists the running harnesses, and
   clicks `Stop daemon`.
9. The helper sends `stop`.
10. The reply names the harnesses about to end. They are logged.
11. The daemon runs the shutdown of slice 9.
12. The daemon closes the connection after the reply is delivered.
13. The helper sees the close and exits 0.

### Left for later

- #800: the app bundles the helper and starts it after the daemon, passing
  `--identifier`, `--data-dir`, `--log-dir`, `--scheme` and `--label` (and
  `--app-exe` since #918). It restarts the helper on launch when the
  daemon is up and the helper is not. Done in slice 11.
- A try on a Linux desktop (GNOME with and without the AppIndicator
  extension, KDE), and the system packages in the workspace CI job.

### Verified on

Windows and macOS. The whole gate ran on both: fmt, clippy and tests for
the workspace and for `app/src-tauri`, then tsc, vitest and biome. That
includes the two tests in `crates/skeind/tests/tray.rs` against a real
`skeind`.

Windows, live: the helper ran against an isolated `skeind` with one shell
harness running. It connected and stayed up with no icon warning in its
log. When the daemon process was ended, the helper exited by itself
within seconds. Started with no daemon, it exited with code 1.

macOS: the binary builds. Run over ssh with no daemon, it exited with
code 1. Over ssh the icon cannot be shown, because a tray icon needs a
GUI session.

Windows, on screen (the gate renders no pixels, so Stefan looked,
2026-12-04): the icon shows in the notification area with the tooltip
"Skein (tray test): 1 harness running". The menu and the stop submenu
match the shape above. Open Skein brought the running release app to
the front. Stop daemon and 1 harness ended the test daemon and its
harness, and the icon went away; the helper's log names the harness and
then the socket closing.

macOS, on screen (Stefan ran the helper in Terminal against an isolated
`skeind` with one shell harness, 2026-12-04): the icon shows in the menu
bar, in colour. The menu and the stop submenu match the shape above.
Open Skein opened the release app. Stop daemon and 1 harness ended the
test daemon and its harness, and the helper's log names the harness and
then the socket closing. While the helper ran, `lsappinfo` listed it as
type `UIElement` and it was not in the visible process list, so it has
no Dock icon. That Open Skein went through the OS opener and so reached
the release app by the OS's choice; since #918 it starts the app that
started the helper (see "macOS launch as built (#917, #918)").

Linux was not built and no desktop environment was tried.

## Slice 11 as built (#800)

The cutover. The app no longer embeds a daemon: it finds or starts
`skeind`, connects over the socket and is only a client. The embedded path
is deleted (D1): no fallback, no Settings switch. `PROTO_VERSION` is 5.

### Three processes

The Tauri app (`skein-app`), the daemon `skeind` and the tray helper
`skein-tray`. All three are built from this repo and bundled. The daemon and
the helper are `bundle.externalBin` entries, found beside the app exe (on
a macOS bundle the helper is the exception, since #917: see "macOS launch
as built (#917, #918)").
`app/scripts/build-sidecars.mjs <dev|local|release>` runs `cargo build -p
skeind -p skein-tray` and copies the binaries to
`app/src-tauri/binaries/<name>-<profile>-<triple>` (gitignored). The names
per profile are `skeind-dev` and `skein-tray-dev`, `skeind-local` and
`skein-tray-local`, and `skeind` and `skein-tray` for release. The dev
profile's `beforeDevCommand` runs the script first.

### The app side

- `daemon_proc.rs` locates the helpers, builds the argv and spawns them
  detached with `std::process::Command` (not Tauri's sidecar API): on
  Windows with no-breakaway flags, on Unix in their own process group, so
  neither dies with the app. `skeind` gets `--identifier`, `--data-dir`,
  `--resource-dir` and `--log-dir`, and since #1093 `--link-scheme` when the
  build has a deep-link scheme. The tray gets its six (see "Slice 10 as
  built (#799)", "Arguments"), `--app-exe` being the app's own executable.
- `daemon_conn/` holds the connection logic behind injected `Seams`:
  `supervisor.rs` (`connect_or_start`: connect, else start `skeind` and poll
  up to 30 s; `adopt` checks the build, subscribes, installs the
  `SocketLink`, then starts the tray), `launcher.rs`, `reconnect.rs`,
  `restart.rs`, `lifecycle.rs` (stop, status, start), `state.rs`
  (`DaemonState`, event `skein://daemon-state`), `stopping.rs`,
  `swap_link.rs` (the managed link every forwarder goes through) and
  `process.rs` (ends a daemon by the pid in `<data_dir>/skeind.pid`).
- `setup/connect.rs` starts the first connect in setup and waits at most
  10 s. It never fails setup: a daemon that is still coming up shows in the
  banner (`DaemonBanner.tsx`) and the connect goes on in the background.
- `commands/daemon.rs`: `daemon_state`, `daemon_status`, `daemon_stop`,
  `daemon_start`. The frontend has `SettingsDaemon.tsx` and the state
  mirror (`daemonState.ts`).
- Kept from earlier slices: `socket_link.rs` (now the production link),
  `socket_events.rs` (subscribe and replay into the app's event sink) and
  `socket_calls.rs` (answers `design.*`, `files.dirty` and capture).
- Deleted: `setup/embed.rs`, `tauri_paths.rs` and
  `app/src-tauri/src/opencode_sidecar/`.

### Lifecycle choices

- The tray is started by the app each time it adopts a daemon, and skipped
  when the build has no deep-link scheme.
- Quit leaves `skeind` running. With the `stopDaemonOnQuit` pref on
  (default off), quit stops it first: a confirm when harnesses run, a stop
  capped at 25 s, and it fails open so a stuck daemon cannot block the quit.
- A stop announced by the daemon (from the tray, say) puts the app in
  `Stopped`. It does not reconnect from `Stopped`; the user starts the
  daemon from the banner or Settings. An unannounced socket close is a
  crash: the app shows a reconnecting state and `reconnect.rs` loops
  through the same connect-or-start path as boot (`supervisor.rs` `dial`):
  it connects if a daemon answers, otherwise it starts a new `skeind` (and
  the tray), with a backoff between failed attempts. Killing a daemon
  while the app runs therefore brings a new one up within seconds.
  This is about the local daemon. Since #1028 a remote host's announced
  stop is retried like a lost link (see
  [skeind-p3-design.md](skeind-p3-design.md), "Slice 12 as built (#987)").
- `PROTO_VERSION` went from 4 to 5 for the read-only `rooms` request `list`
  (every stored room, archived and retired too), which the app's
  open-request resolution uses.

### macOS launch as built (#917, #918)

Two macOS faults, found in daily use, changed where the tray lives and how
`Open Skein` reaches the app.

**#917: Finder and the Dock could not reopen Skein after Cmd+Q while the
daemon kept running.** The cause was found with `lsappinfo` on a local-profile
build. An executable in `<App>.app/Contents/MacOS/` that creates an
NSApplication (the tray, an accessory app) is registered by LaunchServices
under the enclosing app's bundle path and identifier. It starts as
`UIElement`. After the app quits, a Finder or Dock open finds that entry as
"the running app", activates it and promotes it to `Foreground`: a Dock icon
and no window, and the app is never launched. The quit app being held as
`exited-with-subordinates` (the daemon, the tray and the harnesses stay in
its coalition) is not the cause: with the tray gone, the app reopened while
the daemon was still in that coalition. As a control, the same tray binary run
from `Contents/Helpers/` got no entry under the app's bundle, and Finder
reopen worked four times in a row.

**Fix.** On macOS bundles the tray ships in `Contents/Helpers/` and is
started from there. `skeind` stays in `Contents/MacOS/`, since it creates no
NSApplication. `app/src-tauri/tauri.macos.conf.json` (release, merged by
Tauri on macOS) and `tauri.local.macos.conf.json` (local profile, passed as a
second `--config` by `app/scripts/tauri-build-local.mjs`, which `npm run
tauri:build:local` runs) take the tray out of `bundle.externalBin` and place
it with `bundle.macOS.files`. `build-sidecars.mjs` also writes
`binaries/macos-helpers/skein-tray<suffix>` on macOS. In `daemon_proc.rs`,
`resolve_helper_path` finds the tray at `<exe dir>/../Helpers/<name>` when
the exe dir is `.../Contents/MacOS`, else beside the exe.
`SidecarNames::resolve(external_bin, derive_missing_tray)` derives the tray
name from the `skeind` entry (its suffix on `skein-tray`) only when
`derive_missing_tray` is true, which the one production call site in
`daemon_conn/launcher.rs` sets to `cfg!(target_os = "macos")`; elsewhere a
missing tray entry is still a startup error. Windows, Linux and `tauri dev`
are unchanged: helpers sit beside the exe.

**#918: Open Skein could start a different copy of the app.** The tray used
to open `<scheme>://open` through the OS, so LaunchServices picked any
registered copy with that bundle identifier. An older build from before the
daemon was detached was started that way and ran a second daemon on the same
database. The fix is the `--app-exe` argument and `launch.rs`, described in
"Open Skein" above: the tray starts the app that started it.

```mermaid
flowchart LR
    APP["skein-app, macOS: Contents/MacOS"]
    D["skeind, beside the app exe"]
    T["skein-tray, macOS: Contents/Helpers"]
    APP -->|"1 starts"| D
    APP -->|"2 starts with app-exe"| T
    T -->|"3 Open Skein"| APP
    APP <-->|"4 socket"| D
    T <-->|"5 socket"| D
```

Figure 12: who starts whom, and where the binaries live. Renders this
section, `app/src-tauri/src/daemon_proc.rs`, `daemon_conn/launcher.rs` and
`crates/skein-tray/src/launch.rs`; the text is authoritative (non-normative).

1. The app starts `skeind`, from beside its own exe (`Contents/MacOS/` on
   macOS).
2. The app starts `skein-tray` with `--app-exe` set to its own executable:
   from `Contents/Helpers/` in a macOS bundle, beside the exe elsewhere.
3. `Open Skein` starts that same app: `open -a <this .app> <scheme>://open`
   on macOS, the app exe with the link as its argument elsewhere. A running
   app raises its window.
4. The app talks to `skeind` over the socket.
5. The tray talks to `skeind` over the socket.

**Known limits.**

- `Open Skein` has no fallback, by decision (#918): if the app executable named
  by `--app-exe` no longer exists, the tray shows its "Could not open Skein"
  notice. On a Linux AppImage the executable lives in the AppImage's temporary
  mount, which is gone after the app quits, so the app passes `$APPIMAGE` as
  `--app-exe` when it is set on Linux (absolute, non-empty; #924) and `Open Skein`
  starts the AppImage file itself. This has not been tried live on Linux.
- Since #923 the tray reads `--data-dir`, `--log-dir` and `--app-exe` as
  OS-native paths. Only `--identifier`, `--scheme` and `--label` must be UTF-8;
  a non-UTF-8 value there makes it exit at start.

**Verified.** On macOS 27.2 (Apple Silicon) with a local-profile build and the
default settings, after Cmd+Q the app reopened from Finder and from the Dock
and adopted the running `skeind`. `lsappinfo` listed the tray as its own
`UIElement` entry whose bundle path is the helper executable and which has no
bundle identifier, never as the app and never `Foreground`. Tray `Open Skein`
opened and raised this build while six other app copies with the same
identifier were on disk, and after `kill -9` of `skeind` the app started a new
`skeind` and tray. Windows and Linux were not run live for this change (reasoned
from the code; the pre-commit gate runs on Windows).

### What did not change

`skeind` still builds an `InProcessTransport` and an `InProcessLink`
itself (`crates/skeind/src/run.rs`): that link is how its socket server
reaches the dispatcher. The app no longer uses either. `Paths` is a plain
struct built by `skeind` from its arguments. `skeind` calls `start_rooms`
at its own start, so open rooms' harnesses start with no client (D5).

## Slice 3 remainder as built (#842)

Slice 3 (#759) made the daemon start open rooms' harnesses at its own
start. This part moves what the app still decided before a harness
mounted: the missing-folder and repo-mismatch verdicts, the last terminal
size and the resume marker. `PROTO_VERSION` is 12. The same bump carries
#970's removals: the `rooms` request `apply` (with `RoomMutation`) and the
ensure request's `run_shell` field (see "Legacy apply request and run_shell
removed (#970)" in skeind-p2-design.md).

### The last terminal size

`Harness.lastSize` (`TermSize {rows, cols}`, `crates/skein-proto/src/rooms.rs`)
is daemon-owned: `PatchHarness` refuses it (`owned_field`, in
`OWNED_HARNESS_KEYS`) and it is not in the structural key. Only the size
owner's applied size is recorded, never a non-owner's proposal and never the
no-view default (`harness_runner/view_size.rs`). It is noted after a view's
ensure (a spawn or an attach) and after an owner `pty` resize
(`dispatch/pty.rs`). A note only marks the size pending and wakes the worker
for a size flush alone (`Poke::poke_size`, `Wake::Size`), with no room
re-evaluation and no start pass; the
`skein-runner-reconcile` worker writes it with `edit_harness` (origin
`daemon-runner`), at most one record write per harness per 2 s, and the last
size always lands. A start with rows or cols 0 (no view) uses the stored size,
raised to the engine minimum, else 24x80.

### The harness-started event

`skein://harness-started` (`crates/skein-proto/src/harness_started.rs`) is
emitted by `harness_runner/started.rs` at the end of the new-spawn path of
`ensure_running` and after a successful structured start, through the seq-stamping event sink, so it carries `seq`
and is in the replay log. The payload is `{roomId, harnessId, start,
initiator, sessionId, sessionDropped, seq}`. `start` is `fresh`, `resumed` or
`shell`; `initiator` is `view`, `reconcile` or `agent`. `resumed` means
exactly that the argv resumes: Claude `--resume`, opencode `--session`, Hermes
resume, and only when the session probe answered Exists. Missing, Unknown, no
stored id and Claude `--session-id` are `fresh`. A spawn that dropped the
stored id (#679) reports `fresh` and `sessionDropped: true`. Nothing is
emitted for an attach, a refused or failed spawn, or an ensure that finds a
structured session running. What `resumed` and `sessionDropped` mean for a
structured start is in `structured-mode.md`, "The harness-started event".
There is no `harness_events` row, because that table logs phase
transitions. No client consumes the event yet.

### The repo gate in the daemon

`Room.gate` (`missingFolder` or `repoMismatch`, absent = not gated) is
daemon-owned. `repoIdentity` and `repoRoot` are too: `PatchRoom` refuses all
three (`owned_field`), and a client sets `repoIdentity` and `repoRoot` only in
a new room's record at `CreateRoom` and in `RepointRoom`'s parameters. The
daemon writes the rest through `RoomStore::edit_room`
(`room_store/edit_room.rs`, origin `daemon-gate`), which writes and
broadcasts nothing when the room did not change.

`room_gate::evaluate_room` looks at the disk and git only and keeps the rules
of the old `compareIdentity`:

- A missing folder gates an open room as `missingFolder`. The folder is
  looked at with `room_gate::folder_state` (`Present`, `Missing`, `Unknown`,
  on `std::fs::metadata`): only a folder that is gone or is not a directory is
  `Missing`. Any other filesystem error is `Unknown`, and the stored gate stays
  as it is (`RoomVerdict.keep_gate`). `SpawnPlan::from_record` uses the same
  helper, so an `Unknown` folder is attempted and fails as an ordinary spawn
  error.
- A different repository gates it as `repoMismatch`. In both cases the stored
  identity and `repoRoot` stay as they are; `repoRoot` is never cleared.
- Otherwise the room is not gated and `repoRoot` is re-derived. A room with no
  stored identity gets one only when the folder is a non-shallow repo with a
  root commit. A shallow clone is unknown: never stored, never flagged.
- An archived room is never gated (a stored gate is cleared), but the
  backfill still runs.

Figure 13: how a verdict is made, stored and used. Renders this section; the
text is authoritative (non-normative).

```mermaid
flowchart TD
    LOAD["Rooms load: request_reconcile"]
    OPEN["Worker: open rooms re-evaluated"]
    REQ["recheckGate, confirmSameRepo"]
    EVAL["evaluate_room: disk and git"]
    EDIT["edit_room, origin daemon-gate"]
    EVT["rooms-changed with Room.gate"]
    CARD["App: gatedRooms, cards"]
    SW["Worker: start pass, start_wanted"]
    ARCH["Worker: archived rooms re-evaluated"]
    SKIP["Gated room skipped"]
    PLAN["SpawnPlan::from_record disk check"]
    SPAWN["Spawn, harness-started"]
    REF["Spawn refused for the folder"]
    NOTE["note_gate_refusal"]

    LOAD -- "1" --> OPEN
    OPEN -- "2" --> EVAL
    REQ -- "2" --> EVAL
    EVAL -- "3" --> EDIT
    EDIT -- "4" --> EVT
    EVT --> CARD
    OPEN --> SW
    SW -- "gated" --> SKIP
    SW -- "not gated, 5" --> PLAN
    SW --> ARCH
    ARCH -- "2" --> EVAL
    PLAN -- "folder fine" --> SPAWN
    PLAN -- "missing or other repo" --> REF
    REF -- "6" --> NOTE
    NOTE --> EDIT
```

1. A rooms load does no gate work. Its ready callback calls
   `HarnessRunner::request_reconcile` (`harness_runner/desired.rs`), which sets
   a `reevaluate_all` flag and pokes the worker, so the load reply waits for no
   folder check; the first starts do, since the worker judges every open room
   (folder and git) before the start pass. One worker pass (`poked_pass`) then
   re-evaluates the open rooms that need it (all of them after a load,
   otherwise those whose `(cwd, archived, repoIdentity)` changed, which covers a create, an
   unarchive and a repoint from any origin), runs the start pass, and
   re-evaluates the archived rooms (identity backfill). A gated room is thus
   judged before the worker tries to start it. The two new `rooms`
   requests `recheckGate {roomId}` and `confirmSameRepo {roomId}` evaluate one
   room on demand. `recheckGate` replies with the resulting gate;
   `confirmSameRepo` ("It's the same repo") stores the folder's identity,
   clears the gate and re-derives `repoRoot` in one edit. Its errors are
   `unknown_room`, `folder_missing` and `not_storable` (not a repo, no
   commits, or shallow); nothing changes on a refusal.
2. `evaluate_room` looks at the disk and git for the room.
3. `apply_verdict` and `apply_verdicts` write the result through `edit_room`.
   A verdict that raced a repoint, an archive or a change of the stored
   identity (a confirm) is dropped; a refusal judged against an older identity
   sets no gate either.
4. The change goes out as `rooms-changed`. The app derives its two card sets
   from `Room.gate` (`app/src/roomGate.ts` `gatedRooms`). Every store edit
   also reaches the runner's observer, which pokes the worker.
5. `start_wanted` skips a room whose stored gate is set. For the others,
   `SpawnPlan::from_record` (`harness_runner/gates.rs`) still checks the
   folder and the identity at spawn. That check is the enforcement; the gate
   is a record of the last look.
6. A spawn refused for `FolderMissing` or `RepoMismatch`, for a PTY and a
   structured harness alike, goes through one helper,
   `harness_runner/refusal.rs` `note_gate_refusal`: it forgets the harness's
   applied entry and sets the room gate, so the verdict is right even when the
   folder changed after the load (an archived room is not gated) and a lifted
   gate starts the harness on the next pass with no client. A `FolderMissing`
   that comes from a harness's own `cwd`, when that differs from the room's,
   does not gate the room.

### The app

`app/src/roomGate.ts` derives the missing and mismatched id sets from
`room.gate`. The webview no longer probes folders or identity at hydrate,
unarchive or repoint, and sends no `repoIdentity` or `repoRoot` patches.
`app/src/repoIdentity.ts` is deleted. It calls `rooms_recheck_gate` when the
active room changes and after "recreate worktree", and
`rooms_confirm_same_repo` for "It's the same repo"; a `not_storable` or
`folder_missing` refusal is a toast and the room stays blocked. At unarchive
the cards now follow the daemon's verdict, so a harness pane may show briefly
before the card appears. The daemon refuses the spawn either way.

### Limits

- With no client and no rooms load, a folder that comes back is not noticed:
  there is no watcher on it. A recheck or an app attach finds it.
- The folder and git checks run on the single reconcile worker thread, so a
  hung network path delays all starts and size flushes.
- `find_rooms_for_path` and open-request resolution still compute from the
  disk and do not read `Room.gate`.
- An ownership change of a terminal by keystroke is not recorded until the
  next owner resize.
- A size still pending when skeind shuts down or the harness stops is lost.
- A structured harness has no terminal, so it has no size.

### Live checks

1. Use an isolated profile as in `docs/e2e-dev-driving.md`.
2. With a standalone skeind and no app: move an open room's folder away and
   start skeind. From `skeind.log`, confirm that its harnesses are not
   started and that the room carries the gate. Move the folder back and
   confirm that a recheck (or an app attach) starts them.
3. Point a room at a different repository. Confirm `RepoMismatchCard` shows
   from the daemon's verdict, and that "It's the same repo" lifts it.
4. Resize a terminal, stop skeind and the app, start skeind alone, attach, and
   confirm the first `grid` event is the stored size, not 24x80.
5. Watch `skein://harness-started` after a skeind restart: `resumed` for a
   harness with a stored session the tool still has, `fresh` otherwise.

## The event stream

Today most events have no seq, and a client that was away has no way to
ask what it missed. P2b gives every broadcast event one per-daemon seq.

- A wrapper around the `EventSink` stamps each event with the next
  number from one counter. The existing phase seq becomes this seq.
- A bounded in-memory log keeps the most recent events.
- `subscribe(since)` returns the events after `since`, or `gap` when
  `since` is older than the log or the daemon instance id differs.
- On `gap` the client re-reads its snapshots (rooms, the phase
  snapshot, mail, review counts) and continues from the current seq.

This is #757 folded in: the seq on `RoomsChanged` and the rooms
snapshot on connect are the same mechanism.

The Live Context feed needs no replay log. It is backed by sqlite
(`harness_actions` rows) and already re-reads from there. Only live
state that has no row needs the seq log.

The per-room `Room.revision` stays. It guards `PatchRoom` and
`PatchHarness` against stale writes. The seq orders events; the
revision orders edits. They answer different questions.

## The PTY channel and the snapshot

This section is superseded by
[skeind-terminal-design.md](skeind-terminal-design.md). The engine, the
frame format, the gate and the slices are specified there. What still
holds is restated here for the new model.

Fan-out. Each PTY's output goes to its engine and to a set of
subscribers. The set replaces the single `SinkSlot`. This is #760
folded in.

- Attach adds the viewer and cuts its first frame under one lock. The
  first frame is a full redraw, history then screen. No output falls
  between the two.
- With no subscriber, the engine still keeps the screen. It answers
  the cursor query from its real cursor position, not the fixed `1;1`.
- One size owner: the last active client sets the PTY size. The size is
  re-asserted when that client becomes active again. Smallest-wins is
  rejected (epic #575).
- The one-row repaint hack goes away. The first frame is the repaint.
- The Hermes screen phase reads the engine screen with no client. P2a
  left it as `unknown` without one.

```mermaid
sequenceDiagram
    participant U as App
    participant D as skeind
    participant E as Engine
    participant H as Harness
    U->>D: 1 quit, connection closes
    H->>D: 2 output keeps arriving
    D->>E: 3 feed bytes, no subscriber
    U->>D: 4 relaunch, connect, hello
    D->>U: 5 hello answer, daemon instance id
    U->>D: 6 subscribe since seq
    D->>U: 7 events after seq, or gap and snapshots
    U->>D: 8 attach harness, size
    D->>E: 9 add viewer and cut first frame under one lock
    D->>U: 10 full redraw, history then screen
    H->>D: 11 more output
    D->>U: 12 frames
```

Figure 2: quit, keep running, relaunch, reattach. Renders sections "The
event stream" and "The PTY channel and the snapshot"; the text is
authoritative (non-normative).

## Lifecycle

Starting. At its first start the app looks for the daemon's socket for
its own profile. If it is there, the app connects. If not, it spawns
`skeind` detached and waits for the socket (D3). Detached means its own
process group, no console window on Windows, and outside the app's job
object, so it does not die with the app. The dev profile does the same,
so `tauri dev` also runs two processes.

Single instance. Two daemons on one `skein.db` erase each other's rooms
(the same hazard the app's single-instance plugin guards). Two rules:

- The socket name is derived from the profile identifier, so the three
  profiles never meet.
- The daemon takes an exclusive lock file in the data dir before it
  opens sqlite. A second daemon that cannot take the lock exits.

The app's own single-instance plugin stays, registered first.

Running. The daemon runs until it is stopped. It never exits by itself
when idle, with or without clients (D3). While no client is attached the
tray icon is the user's view of it (D4).

Stopping. Four things ask the daemon to shut down, and each names the
running harnesses first:

- the app's option "stop the daemon when I quit", off by default, on
  quit;
- the tray menu;
- the update flow (D6);
- a `hello` version mismatch, where the app offers the restart.

A plain quit with the option off leaves the daemon running. A stop
ends the tray helper too.

Tray helper. The app starts `skein-tray` after the daemon. On launch,
if the daemon is up and the helper is not, the app restarts the helper.
The helper exits when its socket closes (D4).

Daemon crash. The app sees the socket close. It shows a reconnect
state, starts a new daemon and reconnects. The new daemon has a new
instance id, so the client takes fresh snapshots. The new daemon
starts every open room's harnesses itself, with resume (D5), and the
app's views attach to them. If no app is running when the daemon dies,
nothing restarts the daemon: the next app launch starts it and
everything comes back.

Process trees. This is #190, landed on main on 2026-11-18 (PR #790).
Its code is `crates/skein-procprio/src/tree.rs` and
`crates/skein-daemon/src/pty/tree.rs`. Every harness PTY child is put in a Windows job object
with KILL_ON_JOB_CLOSE, and the job handle is held by the process that
spawned the child, so the whole tree dies when that process exits. On
Unix a kill sends SIGHUP and then SIGKILL to the child's process group.
Consequences:

- In detached mode the job handle must be owned by the `skeind` process,
  never by the app. That holds automatically as long as only `skeind`
  spawns PTYs.
- The app must start `skeind` outside any job object of its own (see
  "Starting" above).
- On Windows a daemon exit or crash takes every harness tree with it.
  That is intended: durability is resume.
- On Unix there is no kill-on-close equivalent. After a daemon crash
  (not a clean stop) children are ended only by the PTY closing, and a
  leftover process group is possible. See Risks.

Logging. The daemon writes its own daily log in the profile's log dir.
The app keeps its own. The two are separate files, so neither process
holds a file the other rotates.

Environment. The daemon inherits the environment of the app that
started it. The spawn-env probe (login shell PATH merge, host-terminal
identity stripping) keeps running in the daemon. A daemon started from
an old app session keeps that session's environment until it restarts.

```mermaid
stateDiagram-v2
    [*] --> NoDaemon
    NoDaemon --> Starting: app spawns skeind
    Starting --> RunningWithClients: socket up and client connects
    RunningWithClients --> RunningWithoutClients: last client leaves and tray visible
    RunningWithoutClients --> RunningWithClients: a client connects
    RunningWithoutClients --> Stopping: stop from the tray
    RunningWithClients --> Stopping: stop on quit or tray or update or version mismatch
    Stopping --> NoDaemon: harnesses stopped and lock released
    RunningWithClients --> NoDaemon: daemon crash
    RunningWithoutClients --> NoDaemon: daemon crash
```

Figure 3: daemon states. There is no idle exit. Renders section
"Lifecycle"; the text is authoritative (non-normative).

## Durability

The daemon starts what the app starts today (D5). This is #759 in its
simplest form (slice 3).

- At its start the daemon ensures every PTY harness of every open (not
  archived) room runs, through `ensure_running`, with resume. It does
  not wait for a client. `reconcile` on `RoomStore::observe`, which
  today only stops harnesses, now also starts them.
- Before it starts a room's harnesses the daemon runs the checks the
  app runs today: the missing-folder check and the repo identity check
  (see D5 for the verified paths). A gated room mounts nothing.
- A harness started with no view needs a size. The daemon uses the last
  known size, a daemon-owned field on the harness record
  (`#[serde(default)]`), or a fixed default when none is stored. The
  first attaching client becomes the size owner and resizes.
- Each start-time resume is marked in the event stream, so a client
  that was away sees "harness X was resumed" and does not guess.
- An app that connects mounts the same harnesses and attaches to the
  running ones. The new daemon instance id in `hello` tells it to take
  fresh snapshots.
- Quitting the app no longer stops harnesses. They keep running in the
  daemon, and the reattach shows their styled screen.
- A richer per-harness desired run state and a restart generation stay
  as #759 describes them. The slice implements #759 and closes it, or
  leaves that remainder there.

The spawn already derives its argv from the record and probes that the
session exists (`harness_argv/spawn.rs`, #752). A resume therefore
needs no new argv logic, only the start-time trigger.

D1 of the P2a doc still holds: a token lives as long as the daemon, so
a resumed harness gets a fresh token and fresh environment at spawn.

## Settings and state

Daemon-owned, unchanged: `skein.db` and `settings.json` in the profile
data dir. That covers spawn settings, tool groups and default agents.

Client-owned, unchanged: webview localStorage UI prefs, the updater,
the CLI shim, OS notifications and open requests.

New: one option, "stop the daemon when I quit", off by default (D3). It
is a client setting, because the app reads it at quit and the daemon
does not need it. Proposed, not confirmed: store it in a small client
file beside the app's own config. There is no embedded or detached
setting (D1). Nothing else is new.

## Migration from the embedded daemon

The same `Daemon` code runs before and after the cutover. Only the link
differs: an in-process link, then a socket link. There is no second
implementation of any feature, and (D1) no embedded path survives the
cutover.

Order the work so main stays shippable at every step:

1. The engine, the encoder and the fan-out land behind the developer
   flag, then the flip makes frames the only terminal path (terminal
   doc, "Delivery"). The flip lands before the socket PTY channel and
   the cutover.
2. The daemon starts every open room's harnesses at its own start
   (slice 3). In embedded mode that is before the views mount, and the
   views attach to the running harnesses.
3. The event seq lands in embedded form. A webview reload already
   catches up.
4. The dispatcher lands, with the in-process link as its only caller.
5. The binary, the socket, the stream channels, the client crate and
   the daemon-side lifecycle land (slices 6 to 9). Nothing starts them
   yet.
6. The tray helper lands (slice 10). Nothing starts it yet.
7. One cutover slice (slice 11) switches the app to the socket, starts
   `skeind` and the tray helper itself, and deletes the embedded path
   (`app/src-tauri/src/setup/embed.rs` and the in-process link as a
   product path). An in-process link may stay as a test fixture.

There is no Settings switch at any point; the terminal work has a
temporary developer flag (T4). Rollback is a revert of the cutover.
Dogfood on the local-release profile before a release.

The dev profile (`tauri dev`) also runs two processes after the cutover.

Bundling. Three executables ship in the app bundle: the app, `skeind`
and `skein-tray`. `skeind` is a Tauri external binary. Each of the
three gets a per-profile exe name for the same reason as #293: the
Windows installer refuses to run while a process of its own exe name is
alive, and a detached daemon and a tray helper are exactly that. The
update flow stops both before the install (D6). See Risks.

## Proposed decisions not put to the user

Each is Proposed. They follow from the epic's standing decisions or
from the shape of the code, and can be reopened.

- Proposed: one dispatcher shared by both links. The in-process link
  and the socket call the same `dispatch` until the cutover, so the two
  cannot drift.
- Proposed: the shell proxies and the webview never opens the socket.
  The webview keeps its Tauri IPC, the webview needs no socket
  permission and the 105 command names stay.
- Proposed: one seq for all events, with #757 folded in. One counter is
  simpler than one per event kind, and the phase seq already is one.
- Proposed: N subscribers per PTY with #760 folded in. Several clients
  on one daemon need it, and it removes the repaint hack.
- Proposed: a lock file in the data dir plus a profile-derived socket
  name give single instance. The lock guards sqlite; the name keeps
  profiles apart.
- Proposed: the app starts both `skeind` and the tray helper, and the
  helper is a small windowless Tauri binary (D4; the toolkit is
  confirmed in its slice).

## Slices

Each slice ships alone and keeps main shippable. Slices 3 to 10 change
the product only in ways a user can only improve, or not at all; the
terminal slices (T-1 to T-6) land behind a developer flag until T-6
flips it. Slice 11 is the cutover.

1. **Terminal engine and redraw frames (T-1 to T-6).** Specified in
   [skeind-terminal-design.md](skeind-terminal-design.md), "Slices":
   T-1 engine trait and replay gate (#793), T-2 redraw encoder, T-3
   PTY subscribers, frame scheduler and size owner (#760), T-5 the
   daemon reads its own screen, T-4 the view in frame mode, T-6 the flip
   that deletes the raw path. They run in that order: T-1, T-2, T-3,
   T-5, T-4, T-6. Slice numbers 3 to 12 are unchanged.
2. (Folded into slice 1: T-3 is the fan-out, #760.)
3. **Daemon start spawns open rooms' harnesses (#759).** The two-way
   reconcile at start, the repo identity and missing-folder gates in the
   daemon, the last known size on the record, and the resume marker
   events. Files: `crates/skein-proto/src/rooms.rs`,
   `crates/skein-daemon/src/room_store/`, `harness_runner/` (reconcile),
   `boot_resume.rs`, and a new repo identity module in the daemon. The
   daemon already has `git.rs` `check_identity` and `RepoIdentityDto`,
   and `harness_runner/gates.rs`, which refuses `FolderMissing` and
   `RepoMismatch` at spawn; `skein-git` `repo.rs` supplies the root
   commits. On the app side `app/src/repoIdentity.ts` and the hydrate
   path (`useRoomsStore.ts`, `useRoomsHydrate.ts`) keep only the display
   side. Follows T-3, because both change `harness_runner/`. Ships in
   embedded form: the daemon starts harnesses before the views mount,
   and the views attach to them. Implements #759 and closes it, or
   leaves the richer desired-state remainder there.
4. **Event seq and replay (#757).**
   `crates/skein-daemon/src/event_sink.rs` plus a new seq log module,
   `harness_phase/stream.rs`; `crates/skein-proto` (the event
   envelope); `app/src/phaseMirror.ts`, `roomsSync.ts`,
   `useRoomsSync.ts`, `mailHeldMirror.ts`. Independent of 1 to 3. It
   landed in embedded form; see
   [skeind-event-sink.md](skeind-event-sink.md).
5. **Request dispatcher and link trait.** (Built, #794; see "Slice 5 as
   built (#794)".) New request and response
   types in `crates/skein-proto/src`, new
   `crates/skein-daemon/src/dispatch/`, and `transport.rs` (the link
   trait and the in-process impl). The Tauri commands become
   forwarders: `app/src-tauri/src/commands/*`,
   `review_surface/commands.rs`, `review/commands.rs`,
   `agent_api/commands.rs`, `resume.rs` and
   `harness_actions_hermes.rs`. Large and mechanical. Split by command
   group into several pull requests: rooms; harness runner and pty;
   phase and delivery; review and review surface; git and fs; spawn env
   and settings; the rest. No behaviour change. An old and a new path
   never coexist for one command. Depends on #583 closing (open: see
   "Still open"). Its pty and harness-runner command group also follows
   T-3 and slice 3, because they change the attach signature and the
   runner that those forwarders wrap. Slices 3, 4 and this one all add
   files to `crates/skein-proto`, different ones; coordinate the
   `lib.rs` re-exports.
6. **`skeind` binary, local socket, hello.** A new `crates/skeind` with
   a thin `main`. Proposed over a `[[bin]]` in `skein-daemon`, because
   a separate crate keeps the library free of a `main` and of CLI
   parsing, and keeps `cargo tree -p skein-daemon` as it is. Add
   `crates/skein-daemon/src/transport/` (framing, the pipe and socket
   listeners, hello); the existing `transport.rs` becomes
   `transport/mod.rs`. Add a new `crates/skein-client`, the connecting
   side, reusable by the tray helper, a later CLI or a mobile bridge,
   and used by `app/src-tauri`. Depends on 4 and 5.
7. **Event stream and PTY channels over the socket.** `subscribe(since)`
   and `gap` over the link, binary PTY frames, the socket
   implementations of `EventSink` and `StreamSink<PtyEvent>` on the
   daemon side and their counterparts in `crates/skein-client`, and
   attach, detach, resize and input over the link. Files:
   `crates/skein-daemon/src/transport/`, `event_sink.rs`,
   `stream_sink.rs`, `crates/skein-client` (new),
   `app/src-tauri/src/tauri_event_sink.rs` and `tauri_stream_sink.rs`.
   Depends on T-6, 4 and 6.
8. **Daemon-to-client requests routed by capability.**
   `crates/skein-daemon/src/agent_api/client.rs` (`ClientRequests` and
   `WebviewCapture` routed by capability),
   `app/src-tauri/src/tauri_client.rs`. Depends on 6.
9. **Daemon lifecycle, daemon side.** The lock file, a stop request that
   names the running harnesses, the daemon's own logging, and running
   with no client attached (`crates/skein-daemon`, `crates/skeind`).
   Depends on 6.
10. **Tray helper.** A new crate, working name `crates/skein-tray`, a
    `client_kind: tray` client with the icon and its menu (open Skein,
    running-harness count, stop). It owns only that crate and its menu.
    Bundling and starting it belong to the cutover. Depends on 6 and 9
    (it needs the stop request and the running-harness count). It lands
    before the cutover; D3 wants it in the same release.
11. **Cutover.** It alone owns `app/src-tauri/tauri.conf.json`,
    `.github/workflows/release.yml` and `app/src-tauri/src/setup/` for
    all three executables. The app finds, starts and connects to
    `skeind`, starts the tray helper, and restarts the helper on launch
    when the daemon is up and the helper is not. It reconnects on a new
    daemon instance; the daemon itself restarts the harnesses (slice
    3). It adds the stop-on-quit option and the update flow (stop the
    helper and the daemon, install, start), and bundling. It deletes the
    embedded path of `app/src-tauri/src/setup/embed.rs`. The dev profile
    runs two processes. Files: `app/src-tauri/src/setup/`, `lib.rs`,
    `app/src/exitGuard.ts`, `SettingsModal.tsx`,
    `app/src-tauri/tauri.conf.json`, `.github/workflows/release.yml`.
    Depends on T-6, 3, 7, 8, 9 and 10.
12. **Docs** (done in #801). CLAUDE.md (including its "spawns nothing; a harness starts
    on its first request" sentence), docs/skeind-p2-design.md (the
    phase 2a "a harness starts on its first request" wording, for
    daemon start), docs/agent-api.md, docs/skeind-crates.md,
    docs/e2e-dev-driving.md, docs/skeind-terminal-design.md,
    docs/skeind-port-review.md (its "snapshot then live bytes"
    wording). The #584 and #575 wording needs no change
    under D5. Depends on 11.

Parallel work. Slices 1, 4 and 5 touch different areas and can run side
by side once their preconditions hold. Within slice 1, T-1 has none
left (#190 has landed) and T-2 to T-6 chain behind it in the order T-1,
T-2, T-3, T-5, T-4, T-6. Slice 5 waits for #583 to close. Slices 3, 4 and 5 all add
files to `crates/skein-proto` (different files; coordinate the `lib.rs`
re-exports). Slice 3 follows T-3, and slice 5's pty and harness-runner
command group follows T-3 and 3. Slice 10 can run beside slices 7 and
8.

```mermaid
flowchart TD
    ST["1 Terminal engine and frames, T-1 to T-6"]
    S3["3 Daemon start spawns open rooms"]
    S4["4 Event seq and replay"]
    S5["5 Dispatcher and link trait"]
    S6["6 skeind, socket, hello"]
    S7["7 Event stream and PTY channels"]
    S8["8 Daemon-to-client requests"]
    S9["9 Daemon lifecycle, daemon side"]
    S10["10 Tray helper"]
    S11["11 Cutover"]
    S12["12 Docs"]
    ST --> S3
    S4 --> S6
    S5 --> S6
    ST -.-> S5
    S3 -.-> S5
    ST --> S7
    S4 --> S7
    S6 --> S7
    S6 --> S8
    S6 --> S9
    S6 --> S10
    S9 --> S10
    ST --> S11
    S3 --> S11
    S7 --> S11
    S8 --> S11
    S9 --> S11
    S10 --> S11
    S11 --> S12
```

Figure 4: slice dependencies. A dotted edge means only one command
group of slice 5 waits. Renders section "Slices"; the text is
authoritative (non-normative). The edges from node 1 to slices 3 and 5
mean T-3; the edges from node 1 to slices 7 and 11 mean T-6.

## Risks

- **No fallback path.** D1 keeps no embedded mode, so a bad release has
  nothing to fall back to but a revert. Mitigation: the preparatory
  slices ship in embedded form first, the cutover is one revertable
  change, and it is dogfooded on the local-release profile before a
  release.
- **The daemon starts a harness the app would have gated.** The app
  blocks a room with a missing folder or a repo identity mismatch before
  anything mounts. Mitigation: the gates move in the same slice (3), and
  the app's existing vitest tables (`repoIdentity.test.ts`,
  `missingFolder.test.ts`) are ported as the spec.
- **Many CLIs start at once at daemon start.** An app launch does the
  same today, so this is no new load; note it when measuring.
- **Engine fidelity.** The daemon's engine is the only parser, so its
  gaps show always. Mitigation: the gate runs first, the trait keeps
  the engine replaceable, parser calls are wrapped in `catch_unwind`;
  see the terminal doc's Risks.
- **A third process, the tray helper, out of step.** It can die while
  the daemon lives, or run a different version. Mitigation: the app
  restarts it on launch, it exits when its socket closes, `hello`
  refuses a version mismatch, and the update flow stops it.
- **Linux tray support.** It depends on the desktop environment.
  Mitigation: the daemon works without the icon, and the app offers the
  stop path as well.
- **Frontend regressions with thin coverage.** Nearly every shipped
  regression has lived in the frontend. Mitigation: each preparatory
  slice ships in embedded form first.
- **Two daemons on one database.** They erase each other's rooms.
  Mitigation: an exclusive lock file taken before sqlite opens, and a
  socket name derived from the profile.
- **A stale or orphan daemon after an update.** Mitigation: hello
  refuses a version mismatch and names it, and the app offers to
  restart the daemon (D6).
- **A leftover process group on Unix after a daemon crash.** #190 (landed,
  PR #790) gives Windows a job object with KILL_ON_JOB_CLOSE,
  so a daemon exit takes every tree with it. Unix has no equivalent: a
  kill sends SIGHUP then SIGKILL to the child's process group, but after
  a crash (not a clean stop) children are ended only by the PTY closing.
  Mitigation: a clean stop kills every group, and the next daemon start
  cannot adopt old children anyway.
- **The Windows installer and running exes.** NSIS refuses to install
  while the exe name runs. Mitigation: per-profile exe names, and an
  update flow that stops the helper and the daemon first (D6).
- **Pipe or socket permissions wrong.** A readable socket is an open
  door to every harness. Mitigation: tests that check the pipe ACL and
  the socket mode, per OS.
- **Added latency on PTY bytes from the extra hop.** The engine and
  encoder also add parse and encode time, measured before the flip
  (T-6). Mitigation: binary frames with no base64, and a measurement of
  keystroke echo before and after slice 11.
- **The dispatcher slice is wide.** About 105 commands move. Mitigation:
  mechanical, by command group, and an old and a new path never coexist
  for one command.
- **#583 is still open.** Slice 5 waits for #583 to close. Slices 1
  to 4 do not depend on #583's remaining work. Mitigation: start slices
  1 and 4 first, and start 5 when #583 closes.

## Acceptance mapping

| #584 acceptance item | Satisfied by |
| --- | --- |
| Quit the app with harnesses running; relaunch; the same harnesses are attached and the feed catches up from `since=<seq>` | T-3 and slice 4 for the styled screen and the catch-up, slices 7 and 11 for the quit and relaunch |
| Kill and restart the daemon; harnesses are re-spawned with resume and the event stream records it | Slice 3 (the daemon starts every open room's harnesses at its own start and marks each resume in the event stream), slice 11 (the app starts the daemon and reconnects). With no app running, nothing restarts the daemon (D5) |
| Emulator check: replay a recorded Claude Code session and compare the snapshot with xterm.js | T-1 and T-2 (the gate's second version: xterm.js fed the raw stream against xterm.js fed the daemon's frames) |
| Parser panics on odd resizes are caught and do not kill the daemon | T-1 (`catch_unwind` in the trait implementation, with a test) |
| `cargo test --workspace`, `cargo test --manifest-path app/src-tauri/Cargo.toml`, `cd app && npm test` pass | Every slice |
| Local socket with filesystem permissions as auth | Slice 6 (D7) |
| `hello { proto_version, client_kind, capabilities }` | Slice 6 |
| Last active client sets the size, re-asserted on reactivation | T-3 |
| Settings: attached vs detached | Dropped (D1): no switch. Slice 11 adds only the stop-on-quit option |
| Default decision | Decided (D1): detached only, slice 11 |

## Proposed child issues

The children were filed as #793 to #801 (P2b-1 = #793, P2b-5 to
P2b-12 = #794 to #801, in order). #757, #759 and #760 were reused. The
changes proposed in
[skeind-terminal-design.md](skeind-terminal-design.md) ("Proposed issue
changes") have not been made on GitHub yet. These are the titles after
those changes:

- skeind P2b-1: engine trait, `alacritty_terminal` implementation and
  the replay gate.
- skeind P2b-2: PTY subscribers, per-viewer frames, attach as a full
  redraw, one size owner (reuses #760).
- skeind P2b, T-2: redraw encoder, grid to VT-subset frames (new).
- skeind P2b, T-4: the terminal view in frame mode (new).
- skeind P2b, T-5: the daemon reads its own screen (Hermes phase, paste
  mode, pane notices) (new).
- skeind P2b, T-6: flip to frames and delete the raw terminal path
  (new).
- skeind P2b-3: daemon start spawns every open room's harnesses, with
  the identity and folder gates, last known size and resume markers
  (reuses #759).
- skeind P2b-4: per-daemon event seq, replay log and `gap` handling
  (reuses #757).
- skeind P2b-5: request dispatcher and link trait, by command group
  (several pull requests).
- skeind P2b-6: `skeind` binary, local socket, framing, hello and the
  client crate.
- skeind P2b-7: event stream and PTY channels over the socket.
- skeind P2b-8: daemon-to-client requests routed by capability.
- skeind P2b-9: daemon lifecycle, daemon side: lock file, stop request,
  logging, running with no client.
- skeind P2b-10: tray helper.
- skeind P2b-11: cutover: the app starts `skeind` and the tray helper
  and connects, reconnect, stop-on-quit option, update flow, bundling,
  delete the embedded path.
- skeind P2b-12: docs, including CLAUDE.md and `docs/skeind-p2-design.md`
  per D5.
