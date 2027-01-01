# skeind P3: remote mode (#585)

Status: design, decided by Stefan on 2026-12-17 (D1 to D20 below). One
detail, the keepalive numbers, is parked in "Proposed decisions not put
to the user". The slices are filed as #976 to #995; nothing is built.

Epic: #575. Design: [skeind-design.md](skeind-design.md). P2a:
[skeind-p2-design.md](skeind-p2-design.md) (#583). P2b:
[skeind-p2b-design.md](skeind-p2b-design.md) (#584). Terminal:
[skeind-terminal-design.md](skeind-terminal-design.md). Events:
[skeind-event-sink.md](skeind-event-sink.md). Explainer:
[explainers/skeind-remote-mode.html](explainers/skeind-remote-mode.html).
Pairing and connecting, as built (#987):
[explainers/hosts-pairing.html](explainers/hosts-pairing.html).

P2b made the daemon a separate process that outlives the app. P3 lets
the app on one machine use a daemon on another. An always-on host runs
the harnesses. The desktop client attaches over a private overlay
network (for example Tailscale) and works in a room as if the daemon
were local.

It depends on #584 (P2b), which is built. It leaves three things alone:
mobile (#589), push notifications (#587) and provisioning checkouts or
credentials on the host. The ssh and tmux `remote` harness kind
([remote-harness.md](remote-harness.md), #568) coexists: skeind remote
mode neither replaces it nor depends on it.

## Goals and non-goals

Goals:

- A client on one machine creates a room against a workspace on another
  host and works in it: terminal, feed, review, files and design
  preview.
- One client holds N daemon connections. A room belongs to exactly one
  daemon. Rooms are keyed by `(daemonId, id)`, never by a bare id.
- Per-device tokens that the daemon issues, lists and revokes. A
  revoked token is refused on the next request and its open connections
  close.
- The link is encrypted and authenticated even when the overlay is
  misconfigured. Reachability is never the only protection.
- A stated policy for version skew between a client and a remote
  daemon.
- The daemon host needs nothing from the client machine: not its paths,
  not its credentials.

Non-goals:

- Multi-user hosts, and protecting a host from its own token holders
  (D1).
- Provisioning checkouts, credentials or Claude Code login on the host.
- A `create_workspace` verb.
- Mobile (#589) and push notifications (#587).
- Uploading files from the client into a remote room (no file upload on
  drop).
- Automatic host discovery (D5): hosts are added by hand.
- Local echo prediction and link compression. Both go to
  `docs/backlog.md` as "measure first".
- A headless Windows host (D8).
- Updating a host from the client (D4).

## Decisions

Each was asked of the user and decided on 2026-12-17. The rest of this
doc follows from them.

### D1. A device token is a login, plus path hygiene

Decided by Stefan, 2026-12-17.

**Decision.** A device token is a full login on the host as the daemon
user. Tokens are all-or-nothing. As defence in depth, a remote client
may name only folders under a stored room or the workspace root, and
may create or repoint rooms only under the workspace root. D12 fixes
the exact rule.

**Reason.** A harness is an agent with a shell. A client can prompt it,
set its `cmd` in a new record and rewrite the spawn settings, so any
narrower promise about what a token can do would be false. The hygiene
limits accidents and cuts the surface a network peer reaches.

**Rejected.**
- No extra path work. Roughly twenty requests accept any folder from the
  caller today (see "Files and path scope"), and from the network that
  is too many.
- Scoped role tokens. They need a permission table over about 100
  requests, and an "operate" role still equals a login.

**Consequences.**
- "Files and path scope" lists the three rules of D12 and the tests.
- `cmd`, spawn settings and prompts are deliberately not restricted.
  The threat model says so.
- Revoke is the one control that matters, so it closes live connections
  (D3).

### D2. TLS always, pinned at pairing

Decided by Stefan, 2026-12-17.

**Decision.** The listener speaks TLS only. The daemon uses its own
self-signed certificate. The client pins the SHA-256 hash of the
certificate's public key (SPKI) at pairing and accepts nothing else for
that host. A custom rustls verifier accepts exactly that key and
ignores the name and the validity dates, so certificate expiry never
forces re-pairing.

**Reason.** The device token must never travel in clear, even with a
wrong bind address or a misconfigured overlay. #585 says reachability
must never be the only protection.

**Rejected.**
- Plain `ws` on the overlay only.
- Certificates issued by the overlay. They tie Skein to one overlay
  product.

**Consequences.**
- The daemon generates a certificate and key on first need (`skeind
  pair` or a `--listen` start). The key file is owner-only. Rotating the key means re-pairing
  every device.
- A change of the public key hash is never trusted automatically
  (Figure 3, refused-certificate).
- A data folder must not be cloned to a second host (see "Restored or
  cloned data folder" under Transport).

### D3. One-time code at pairing, token in the OS keychain

Decided by Stefan, 2026-12-17.

**Decision.** On the host, `skeind pair` prints a one-time, short-lived
pairing string. The client exchanges it once for a long-lived device
token and keeps the token in the OS keychain (a new `keyring`
dependency in `app/src-tauri`). The daemon stores only a hash. A token
has no fixed expiry by default; its last use is recorded; an expiry is
optional. Any paired client or the host command line can list and
revoke devices (D11).

**Reason.** The app has no secret storage today. A keychain is the
smallest honest answer, and a hash on the host means a copied database
yields no tokens.

**Rejected.**
- The token in an owner-only file on the client.
- Printing the long-lived token on the host.

**Consequences.**
- Pairing needs shell access to the host as the daemon user, because
  `skeind pair` talks to the running daemon over its local socket and
  a pairing cannot be opened over the network (D11).
- Linux desktops with no secret service cannot store a token. The
  client refuses with a clear message and never falls back to a
  plaintext file (see Risks).

### D4. Exact protocol match, update on the host

Decided by Stefan, 2026-12-17.

**Decision.** The exact `PROTO_VERSION` match stays. A mismatched host
shows as "needs update" or "newer than this app", with its rooms
unavailable. Local rooms and other hosts are unaffected. A host is
updated by running `skeind update` on it, which fetches the release for
a given version and verifies its signature.

**Reason.** One rule for every transport, no compatibility code for
every wire change, and no update path that has to work across
mismatched versions.

**Rejected.**
- An update triggered from the client. It needs an update path that
  works across mismatched versions.
- A supported version range. It needs compatibility code for every
  wire change.

**Consequences.**
- The app auto-updates by itself, so an app update that bumps the
  protocol makes every remote host "needs update" until `skeind update`
  runs there. This is the accepted cost of D4. Release notes must flag
  protocol bumps.
- The backlog's "Remote release policy" entry is about app releases
  fetching a policy JSON at boot. It does not cover client versus
  remote daemon skew, and D4 does not depend on it.

### D5. A manual host list

Decided by Stefan, 2026-12-17.

**Decision.** Hosts are added by hand in Settings: a name or address
plus a port, then pair. An overlay DNS name works as the address.

**Reason.** It is the simplest thing that works and it asks nothing of
the network.

**Rejected.**
- Overlay peer lookup.
- mDNS. It does not cross overlays and it advertises the daemon to the
  local network.

**Consequences.** No discovery code. The list lives in the app's own
settings (see "The client with N daemons").

### D6. Offline hosts keep their rooms, dimmed

Decided by Stefan, 2026-12-17.

**Decision.** When a host is offline or refused, its rooms stay in the
strip, dimmed, from a small client cache of the room list (ids, names,
order and repo group). A card says why: offline, revoked or needs
update. Terminal, feed, review and files show nothing. Sign-off is
never shown from the cache.

**Reason.** Review data, terminals and files live on the host, and
nothing of them is cached on the client today. A room list is cheap and
keeps the strip steady. Showing a stale sign-off would present an
approval nobody can check.

**Rejected.**
- Hiding the rooms.
- A read-only review cache.

**Consequences.** The cache holds no content. Figure 3 and "The client
with N daemons" define the states.

### D7. The preview is tunnelled through the daemon connection

Decided by Stefan, 2026-12-17.

**Decision.** The app runs a small loopback HTTP forwarder. A remote
room's iframe points at it. Each request becomes a request on the
authenticated connection. The host opens no second port.

**Reason.** The preview server listens only on the host's `127.0.0.1`
and is guarded only by an unguessable path token. A second port on the
overlay address would be guarded by that token alone, and an iframe
cannot easily trust a self-signed certificate.

**Rejected.**
- Serving the preview on the overlay address.
- Deferring the remote preview.

**Consequences.** A new plain request `design.fetch`, paged by offset.
See "Design preview tunnel".

### D8. Linux and macOS hosts

> **Replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O8 and O12, #1204): any skeind on Windows, macOS or
> Linux can be switched to accept connections (built, #1208 and #1209; on
> Windows the data folder must be private). The text below is kept as history.
> What it says about the headless package still holds.

Decided by Stefan, 2026-12-17.

**Decision.** A headless remote host is Linux or macOS in this phase.
That means a standalone package, systemd and launchd units, and
non-interactive environment capture. Windows stays a client. A headless
Windows host is a later issue.

**Reason.** The login-shell environment capture never runs on Windows,
and a headless host needs a service start and a release artifact that
does not need the desktop app.

**Rejected.**
- Linux only.
- All three systems.

**Consequences.** Slice 18 builds the package. A backlog entry records
the Windows host.

### D9. WebSocket as a byte stream

Decided by Stefan, 2026-12-17.

**Decision.** An adapter presents the WebSocket as a plain byte
stream. Message boundaries mean nothing, and the frame code is reused
unchanged. The adapter chunks its writes to stay under the WebSocket
message size limit (tungstenite's default limit is below the 64 MiB
`MAX_FRAME_LEN`), so one frame may span several messages.

**Reason.** `serve_connection` and the client handshake are already
generic over a byte stream. Reuse keeps one framing rule and the
existing golden tests.

**Rejected.**
- One frame per message. It is cleaner for a browser client but adds a
  second framing rule with its own tests.

**Consequences.** The adapter needs a test where a frame larger than one
message round-trips.

### D10. The token is checked at the HTTP upgrade

Decided by Stefan, 2026-12-17.

**Decision.** The client sends `Authorization: Bearer <device token>` on
the upgrade request. A bad token gets 401 before any frame is parsed.
The hello is identical for local and remote connections.

**Reason.** An unauthenticated peer never reaches the frame parser, and
the hello needs no second form.

**Rejected.**
- A token field in the hello. It gives one handshake for both
  transports, but unauthenticated peers reach the frame parser.

**Consequences.** The origin of a connection (local or remote device) is
known before the hello runs.

### D11. Device rights: pair on the host only, any device revokes

> **Pairing part replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O12, #1204), not built yet: pairing opens from a local client, the app's
> button or `skeind pair`. The revoke part stands. The text below is kept as
> history and still describes the code.

Decided by Stefan, 2026-12-17.

**Decision.** A pairing can be opened only from a shell on the host
(`skeind pair`), never over the network. Any paired device can list
devices and revoke any of them, itself included.

**Reason.** It matches "a token is a full login" (D1), while a stolen
device cannot mint new devices.

**Rejected.**
- Revoke only on the host or for oneself.
- Clients opening pairings.

**Consequences.**
- A stolen device can lock the other devices out until someone runs the
  host command. This is accepted.
- The request `devices.openPairing` is refused for a remote origin.

### D12. Path rule for remote connections

Decided by Stefan, 2026-12-17.

**Decision.** For a remote connection every folder or path in any
request must, after resolving symlinks (the same canonicalization as
`ensure_room_scope`), lie under a stored room's folder or under the
workspace root. Creating or repointing a room must be under the
workspace root. Local connections are unchanged. No existing request
changes on the wire.

**Reason.** The review, git, watcher and probe requests carry only a
folder string and no room id, and the same requests run before a room
exists (New room probes), so "bind the folder to the stored room" cannot
be done as written.

**Rejected.**
- Adding room ids to about twenty requests.

**Consequences.** "Files and path scope" has the three rules and the
tests.

### D13. Strip order grouped by host

Decided by Stefan, 2026-12-17.

**Decision.** The local daemon's rooms come first, then each host's
rooms in host-list order, each keeping its daemon's own order. Drag
reorders within one host only. Remote rooms carry a host badge.

**Reason.** Each daemon owns the order of its rooms today.

**Rejected.**
- One global client-side order.

**Consequences.** No global order is stored on the client; the offline
cache keeps each daemon's own order (D6).

### D14. Local rooms keep the native folder dialog

Decided by Stefan, 2026-12-17.

**Decision.** Rooms on the local daemon keep the native folder dialog.
Only rooms on a remote host use the in-app browser.

**Reason.** Local use stays unchanged.

**Rejected.**
- The in-app browser everywhere. One code path, but the OS dialog is
  lost.

**Consequences.** Both pickers exist and the call sites choose by the
daemon.

### D15. Phase inputs with several clients

Decided by Stefan, 2026-12-17.

**Decision.** A keystroke from any client counts as user input for that
harness. The focus mute holds while any attached client reports that
harness focused. This settles the item that
[skeind-p2b-design.md](skeind-p2b-design.md) left under "Still open".

**Reason.** It needs no per-client state beyond "focused".

**As built (#983).** "Reports that harness focused" means the 800 ms
induced-output mute (`MuteInducedOutput`); the daemon keeps it per
client connection.

**Rejected.**
- None put forward.

**Consequences.**
- As built (#983), the mute is 800 ms of ignored PTY output per client
  connection, dropped when that connection closes. Notifications are
  decided in each client, so a harness left focused on an idle second
  machine does not mute them on the other clients.
- This is daemon code (the `harness_phase` inputs) and gets its own
  small slice (8).

### D16. Host commands find the daemon by flags or environment

> **Replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O2, #1204), not built yet: skeind finds
> its own identifier and data folder.
> The text below is kept as history and still describes the code.

Decided by Stefan, 2026-12-17.

**Decision.** `skeind pair`, `skeind devices` and `skeind update` accept
`--identifier` and `--data-dir`, or read `SKEIND_IDENTIFIER` and
`SKEIND_DATA_DIR`. The host setup guide puts the variables in the
user's login profile and in the service unit. A missing or wrong value
gives a clear "no daemon found" error. `skeind pair` errors when the
daemon runs without `--listen`. `skeind update` also needs the host to
reach the release download and a service manager to restart the daemon
(see "Version skew and updating a host").

**Reason.** The commands must find the running daemon, and today skeind
takes its identifier and data folder only as required flags.

**Rejected.**
- A config file.
- Built-in defaults. They would share a desktop app's data folder.

**Consequences.** These commands are Unix-socket flows on Linux and
macOS hosts in this phase (D8).

### D17. The pairing endpoint shares the WebSocket port

Decided by Stefan, 2026-12-17.

**Decision.** `POST /pair` is served on the same listener and port as
`GET /ws`.

**Reason.** One address to type and one overlay or firewall rule. The
unauthenticated call is guarded by the one-time 128-bit code, its 5
minute life and the rate limit.

**Rejected.**
- A separate port open only while pairing. It is a second port to allow
  and to type.

**Consequences.** The listener serves exactly two routes (see
"Transport"), and the pre-auth limits cover both.

### D18. A host with no workspace root is listed but disabled

Decided by Stefan, 2026-12-17.

**Decision.** A connected host with no workspace root appears in the New
room host picker, disabled, with the reason "no workspace root on this
host".

**Reason.** Without a root a remote client cannot create rooms there,
and the reason tells the user what to fix.

**Rejected.**
- Hiding the host. It gives no hint about the cause.

**Consequences.** The picker needs the host's workspace state from the
`workspaces` group (see "The client with N daemons").

### D19. Room links name the daemon as a query

Decided by Stefan, 2026-12-17.

**Decision.** A room link is
`<scheme>://room/<id>?daemon=<daemonId>`, with `harness` beside it as
today. A link without `daemon` resolves against the local daemon.

**Reason.** Existing links, in terminals and notes, keep working with no
compatibility rule.

**Rejected.**
- The daemon id in the path. Old links need a compatibility rule, and
  older builds cannot parse it.

**Consequences.** The daemon's link builder always emits `daemon`.

### D20. The preview forwarder is a loopback HTTP server in the app

Decided by Stefan, 2026-12-17.

**Decision.** The forwarder that D7 describes is a loopback HTTP server
in the app, with the per-room token in the path, the same shape as
today's local preview. D7 stays; this fixes its form.

**Reason.** The iframe, its sandbox and the injected scripts behave the
same on every OS.

**Rejected.**
- A custom URI scheme. Cross-origin iframe and fetch behaviour differs
  between webview engines.

**Consequences.** The app binds one loopback port for remote previews
(see "Design preview tunnel").

## Today

What exists at design time, with pointers. Everything here was read in
the tree on 2026-12-17.

**The wire is generic over a byte stream.** `serve_connection` in
`crates/skein-daemon/src/transport/connection.rs` is generic over
`S: AsyncRead + AsyncWrite + Unpin + Send + 'static`. Only the
listeners (`listener_win.rs`, `listener_unix.rs`) are OS-specific. The
client handshake is generic too. `Endpoint`
(`crates/skein-proto/src/wire/endpoint.rs`) has two variants, `Pipe` and
`Socket`.

**Framing and limits.** A frame header is 9 bytes (kind u8, channel u32
big-endian, length u32 big-endian). `MAX_FRAME_LEN` is 64 MiB and a
hello is at most 64 KiB (`crates/skein-proto/src/wire/frame.rs`). The
hello must arrive within 5 s (`HELLO_TIMEOUT`). At most 256 requests are
in flight per connection (`MAX_IN_FLIGHT`). `MAX_STREAM_BACKLOG` is
64 MiB, and past it the connection is closed
(`crates/skein-daemon/src/transport/outgoing.rs`). There is no ping
frame and no idle timeout.

**The hello.** `Hello {protoVersion, clientKind (app|tray|cli),
capabilities (design|capture|filesDirty)}`. `HelloReply` is `ok
{protoVersion, build, instanceId}` or `refused {protoVersion,
clientProtoVersion, message}`
(`crates/skein-proto/src/wire/hello.rs`). `PROTO_VERSION` is 12
(`crates/skein-proto/src/lib.rs`). A mismatch is refused by name, with a
two-step parse so it can be named whatever else changed. There is no
authentication in the hello. Local authentication is the owner-only pipe
or the 0700 directory with a 0600 socket (P2b D7).

**No persistent daemon id.** `instanceId` is a new UUID per daemon run
(`crates/skein-daemon/src/event_seq.rs`). It names a run for event
replay and says nothing about which daemon this is.

**One link in the app.** The app holds exactly one link, the
`Arc<SwapLink>` managed state
(`app/src-tauri/src/daemon_conn/swap_link.rs`,
`app/src-tauri/src/commands/link.rs`). About 100 forwarder commands
carry no daemon selector. Events are forwarded with name and payload
unchanged (`app/src-tauri/src/socket_events.rs`), with no daemon field.
`adopt` also requires the daemon's build string to equal the app's
(`app/src-tauri/src/daemon_conn/supervisor.rs:297`).

**Frontend stores are keyed by bare ids.** `phaseMirror.ts`,
`harnessInputRegistry.ts`, `mailStore.ts`, `filesRegistry.ts`,
`designControl.ts`, `roomsProjection.ts` and about 25 more modules key
by harness id or room id. Room ids are `s` plus 5 base36 characters and
harness ids are `h` plus 5. Ids are minted by whichever side creates
the record: the webview (`app/src/harnessCreation.ts` `newId`) or the
daemon for agent verbs
(`crates/skein-daemon/src/agent_api/verbs/harness_build.rs`).
`CreateRoom` carries a whole client-built Room record. Two daemons can
therefore hold the same id.

**The folder dialog.** The native dialog is called at exactly three
places: `app/src/useNewRoomForm.tsx` (`browse`),
`app/src/MissingFolderCard.tsx` and `app/src/RepoMismatchCard.tsx`. The
New room flow then calls `git_inspect_folder`, `list_harness_agents`,
`git_propose_worktree_path`, `git_add_worktree` and `default_cwd` with
that path.

**Client-local path uses.** The terminal file drop inserts the client's
local paths (`app/src/useTerminalDrop.ts`). Terminal path links stat the
local disk (`app/src-tauri/src/terminal_paths.rs`:
`resolve_terminal_paths`, `open_terminal_path`, `files_path_in_room`).
Open-from-outside matches local paths (`open_request/`). `cli_shim.rs`
installs the `skein` command.

**Path scope.** `ensure_room_scope` (`crates/skein-daemon/src/fs.rs:66`)
canonicalizes the path and requires some stored room's cwd as a
component-wise prefix. `room_cwds` reads every stored room, so active,
archived and retired rooms all count. It is called only by the four fs
requests. Review (`dispatch/review.rs`: pending, accept, reject,
discoveryStart), reviewSurface, `git.*` (status, diff, inspectFolder,
repoIdentity, watchStart, headWatchStart, addWorktree, restoreWorktree,
proposeWorktreePath), the resume probes, `spawnEnv.listHarnessAgents`
and `harnessEvents` attach all take a `cwd` or `path` string from the
client with no check against stored rooms. `CreateRoom` and
`RepointRoom` accept any cwd, which then widens the fs scope. A new
`AddHarness` or `CreateRoom` record carries any `cmd`.
`spawnEnv.settingsSave` rewrites the shell, PATH and the structured
adapter path. Existing tests cover a room and its children, a path
outside, and a symlink escape (Unix only). Missing: `..`, a
shared-prefix sibling, a nonexistent path, a Windows junction or
directory symlink, a write through a symlink, and an archived room as
scope.

**The design preview.** One `127.0.0.1:<ephemeral>` listener per
skeind, route `GET /preview/{token}/{*path}`
(`crates/skein-daemon/src/design/serve.rs`). The per-room token lives in
memory and is the only authentication. Responses carry
`Access-Control-Allow-Origin: *` (`serve.rs:3`), so the per-room token
is what keeps a page from reading another room's preview. The iframe src is built in
`app/src/DesignBody.tsx`.

**The agent API.** It binds `127.0.0.1` only
(`crates/skein-daemon/src/agent_api/http.rs`). Per-room agent tokens are
stored in plaintext in sqlite (`agent_tokens`,
`crates/skein-daemon/src/db/agent_tokens.rs`), about 244 random bits
(two UUID v4 values), looked up by value.

**skeind arguments.** `--identifier --data-dir --resource-dir
--log-dir`, all required, with no config file and no environment
variable (`crates/skeind/src/args.rs`). The harness-config bundle is
found under `--resource-dir`.

**The login-shell probe.** `crates/skein-daemon/src/pty/probe.rs` and
`spawn_env.rs`. It runs once at daemon start. The shell is the
`shell` setting, else `$SHELL`, else a hard-coded `/bin/zsh` (macOS) or
`/bin/bash`. The account database is never read. It runs `-l -i -c`
with stdin null, stdout to a spool file, stderr null and a 5 s
deadline. It never probes on Windows. No test covers an unset `$SHELL`
or a start with no TTY.

**No secret storage.** The app has no keyring or stronghold crate.

**No host update.** The updater updates the app bundle. `skeind` and
`skein-tray` ride along as external binaries. Nothing updates a daemon
on another host.

**Terminal sizing and pacing.** The last active client owns the PTY
size. Each viewer has at most one pending frame, so a slow viewer skips
states ([skeind-terminal-design.md](skeind-terminal-design.md)). No
local echo prediction exists anywhere.

## Target

One client, a set of daemons. The local daemon is reached over the pipe
or Unix socket exactly as today. Each remote daemon is reached over
`wss` inside the overlay network. Everything that runs a harness stays
on the host that owns the room.

```mermaid
flowchart LR
  subgraph client["Client machine"]
    app["Skein app: daemon set"]
    keychain["OS keychain: device tokens"]
    fwd["Loopback preview forwarder"]
    app --- keychain
    app --- fwd
  end
  local["Local skeind"]
  app -- "pipe or Unix socket" --> local
  subgraph net["Overlay network"]
    tls["wss with pinned public key"]
  end
  app -- "wss, bearer token" --> tls
  subgraph host["Remote host"]
    rd["Remote skeind: listener on --listen"]
    pty["Harness PTYs"]
    tail["Transcript tail and opencode SSE"]
    api["Agent API on 127.0.0.1"]
    prev["Preview server on 127.0.0.1"]
    db["sqlite and worktrees"]
    rd --- pty
    rd --- tail
    rd --- api
    rd --- prev
    rd --- db
  end
  tls --> rd
  fwd -. "design.fetch over the connection" .-> rd
```

Figure 1: The client with a daemon set, the local daemon and one remote
daemon. Renders sections "Target", "Transport" and "Design preview
tunnel"; the text is authoritative (non-normative).

The shape in words:

- The app owns a set of daemon entries instead of one link. Each entry
  has a link, a connection state, an event subscription and its own
  reconnect.
- The remote daemon speaks the same frames as the local one. Only the
  byte carrier differs.
- The agent API and the preview server stay on the host's `127.0.0.1`.
  No port other than `--listen` is opened, and it serves only `/ws` and
  `/pair`.
- Harnesses, the transcript tail, opencode SSE, the watcher, git and
  review run on the host, next to the worktrees they read. The client
  gets events and frames, not file contents it must interpret locally.
- Resizing reaches the remote PTY in one hop, client to daemon, with the
  last-active-client rule unchanged. This needs no new code; it is a
  live check in the acceptance pass.

## Transport

**One byte stream, WebSocket carrier.** WebSocket binary messages carry
the same byte stream as the local socket. An adapter presents the
WebSocket as `AsyncRead + AsyncWrite`. Message boundaries carry no
meaning. `serve_connection` and the frame codec are reused unchanged.
The adapter chunks its writes to stay under the WebSocket message size
limit (tungstenite's default is below the 64 MiB `MAX_FRAME_LEN`), so a
frame may span messages (D9).

Why WebSocket and not raw TLS: it is a standing decision in
[skeind-design.md](skeind-design.md) ("Transport"), axum is already the
daemon's HTTP stack (enable its `ws` feature), the client side adds
`tokio-tungstenite` with rustls, and WebSocket passes HTTP proxies.

**The listener is off by default.** It starts only when skeind is
started with `--listen <addr:port>`. The address is explicit, with no
default. An unspecified address such as `0.0.0.0` is allowed but logged
as a warning. The app-started local daemon never passes the flag in
this phase. The routes are `GET /ws` (upgrade) and `POST /pair`.
Nothing else is served on that port: not the agent API, not the
preview.

**TLS.** On first need (`skeind pair` or a `--listen` start) the daemon
generates a self-signed certificate and key in the data dir. The key
file is owner-only. They are reused afterwards. The client pins the SHA-256
hash of the certificate's public key (SPKI), not the certificate, and
uses a custom rustls verifier that accepts exactly that key and ignores
name and validity dates. Certificate expiry therefore never forces
re-pairing. `skeind pair` shows the hash. Rotating the key means
re-pairing every device. The daemon already links rustls
(`crates/skein-daemon/Cargo.toml`).

**Restored or cloned data folder.** A clone carries the same
`daemonId`, key and device table, so two hosts would accept the same
tokens. A data folder must not be cloned to a second host. A fresh data
folder gets a new `daemonId` and key, which the client sees as a
different host: the old host entry shows "certificate changed" and must
be removed and re-paired.

**Authentication sits at the HTTP upgrade.** The client sends
`Authorization: Bearer <device token>`. A missing, unknown, expired or
revoked token gets 401 before any frame is parsed. The hello then runs
as today and is identical for local and remote connections (D10).

**Pre-auth limits.** The listener has a TLS handshake timeout and an
HTTP header timeout, a cap on concurrent unauthenticated connections,
and the `/pair` rate limit. `/pair` shares the `/ws` port (D17).

**Daemon identity.** A `daemonId` (UUID v4) is created once and stored
in the data dir. `HelloReply::Ok` returns it next to `instanceId`,
with a display `hostName`. Slice 1 bumps `PROTO_VERSION` to 13 for
this. Every later slice that adds or changes a request, reply or event
bumps it again in that slice, with golden tests: the `devices` group
(slice 2), the `workspaces` group (slice 6), the terminal path resolve
request (slice 16) and `design.fetch` (slice 17). `instanceId` keeps
meaning "this run", for event replay. The `daemonId` is the key the client uses for the daemon
everywhere (see "The client with N daemons").

**Keepalive and reconnect.** Both sides send a WebSocket ping every 20
s. A peer silent for 60 s is dropped. The client reconnects with
backoff of 1, 2, 5, 10 and then 30 s, with no jitter, per daemon, forever
while the host is enabled. Slice 20 checked them; see "Slice 20 as built
(#995)" for what was and was not measured.

**Connection origin.** Each connection carries an origin: `Local`
(pipe or socket) or `Remote { deviceId }`. Local behaviour is unchanged.
The origin is what the path rules (D12), the `daemon.stop` refusal and
the `devices.openPairing` refusal read.

**Backpressure.** It is today's. `MAX_STREAM_BACKLOG` closes a
connection that cannot keep up, and terminal frames already coalesce per
viewer. There is no local echo prediction and no compression in this
phase. Both go to `docs/backlog.md` with "measure first".

The keepalive and reconnect numbers above are parked as starting
points, to be confirmed in slice 20 (see "Proposed decisions not put to
the user"). The check happened in slice 20; see "Slice 20 as built (#995)".

## Device tokens and pairing

**The `devices` table.** A new sqlite table with: id, name, token hash,
created, last used, optional expiry, revoked-at. The token is 256 bits
of randomness (a device token, unlike the 244-bit agent tokens). The
hash is SHA-256 of the token. The lookup is by hash, so no
secret-dependent comparison happens. Agent tokens are untouched.

**The pairing string.** `skeind pair [--name <device>] [--expires
<duration>]` prints one pasteable string holding a one-time code and the
hash of the daemon's public key. The string is pasted, never typed, so
the code is 128 random bits. It is valid for 5 minutes and usable once.
At most one pairing is open at a time: opening a new one voids the old
one. There is no failed-attempt rule, because it would let any overlay
peer burn the code. Failed `/pair` calls are still rate limited per
source address.
`skeind pair` reaches the running daemon over the local socket as a
`clientKind: cli` client (`skein-client`), with the request
`devices.openPairing`, which is refused for a remote origin (D11).
Pairing therefore needs shell access to the host as the daemon user. The
command finds the daemon by `--identifier` and `--data-dir` or by
`SKEIND_IDENTIFIER` and `SKEIND_DATA_DIR` (D16), and errors when the
daemon runs without `--listen`.

**The client side.** Settings, Hosts, Add: an address, a port and the
pairing string. The client connects with the public key hash pinned, sends
`POST /pair {code, deviceName}` and receives `{deviceId, token,
daemonId, hostName}`. It stores the token in the OS keychain under the
`daemonId`. It stores the non-secret host entry (address, port,
public key hash, `daemonId`, name) in the app's own settings.

**Requests.** A new request group `devices` (`openPairing`, `list`,
`revoke`):

- `openPairing`: local origin only (D11), used by `skeind pair`.
- `list`: id, name, created, last used, expiry, revoked, whether the row
  is the caller's own, and the live connection count.
- `revoke {deviceId}`: any paired device may revoke any device, itself
  included (D11).

The host command line has `skeind devices` and `skeind devices revoke
<id>`, which find the daemon as in D16. A stolen device can revoke the
others and lock them out until someone runs the host command (D11).

**Revoke closes connections.** Revoke marks the row and closes every
live connection of that device at once, through a per-device connection
registry. Expiry is checked at upgrade and by a sweep that closes
expired live connections. A revoked client sees 401 on reconnect and
shows the D6 card "revoked".

**Rate limits.** Failed `/pair` calls and failed upgrades are counted
per source address, with a growing delay. Tokens and pairing codes are
never logged.

```mermaid
sequenceDiagram
  participant U as User
  participant H as Host shell
  participant D as Remote skeind
  participant C as Client app
  participant K as OS keychain
  U->>H: 1. run skeind pair
  H->>D: 2. open pairing over the local socket
  D-->>H: 3. pairing string: code and public key hash
  U->>C: 4. paste string, address and port
  C->>D: 5. TLS connect, check pinned public key hash
  C->>D: 6. POST /pair with code and device name
  D-->>C: 7. deviceId, token, daemonId, hostName
  C->>K: 8. store token under daemonId
  C->>D: 9. GET /ws with Authorization bearer
  D-->>C: 10. upgrade, then hello and hello reply with daemonId
```

Figure 2: Pairing, then the first connection. Renders section "Device
tokens and pairing"; the text is authoritative (non-normative).

The steps:

1. The user runs `skeind pair` on the host.
2. The command opens a pairing over the local socket as a `cli` client.
3. The daemon returns the pairing string (code and public key hash),
   which the command prints. The hash comes from the host's own
   terminal, so the user does not trust the network for it.
4. The user pastes the string into Settings, with the address and port.
5. The client connects over TLS and compares the hash of the
   certificate's public key with the one in the string. A mismatch
   stops here.
6. The client posts the one-time code and a device name.
7. The daemon spends the code, mints a token, stores its hash and
   returns the device id, the token, its `daemonId` and its host name.
8. The client stores the token in the keychain under the `daemonId`.
9. The client opens `GET /ws` with `Authorization: Bearer <token>`.
10. The daemon checks the hash, upgrades, and the normal hello runs. The
    reply carries `daemonId`, so the client can confirm it reached the
    daemon it paired with.

## Version skew and updating a host

**The rule.** For a local daemon nothing changes: the app restarts its
own daemon when the build differs (P2b D6). For a remote host only the
protocol must match. Today `adopt` requires an exact build match
(`app/src-tauri/src/daemon_conn/supervisor.rs:297`); for a remote host
that check is relaxed to the protocol alone, and a different build
string is allowed and shown. The local daemon keeps the exact build
rule. The exact `PROTO_VERSION` match stays (D4), with the two-step
parse that names both versions. The app daemon set slice (10) owns this
change, with the acceptance line "a remote daemon with a different
build string and the same protocol is adopted; the local daemon keeps
the exact build rule".

**The outcome.** A mismatched host moves to refused-version in Figure 3:
its rooms stay in the strip, dimmed, and a card says "needs update" (the
host is older) or "newer than this app" (the app is older). The card
names both versions and the exact command to run on the host. Local
rooms and other hosts are unaffected.

**The host package.** `release.yml` also builds
`skeind-<version>-<os>-<arch>.tar.gz` for Linux and macOS. It holds:

- `skeind`;
- the `harness-config/` bundle, so `--plugin-dir` and `OPENCODE_CONFIG`
  resolve on the host (`--resource-dir` points at the unpacked
  directory);
- a systemd unit and a launchd plist template.

It is signed with the same minisign key as the app updater.

**`skeind update [--version X]`.** It downloads that artifact from the
GitHub release, verifies the signature against the embedded public key,
replaces the binary and the bundle, and exits so the service manager
restarts it. Running harnesses on that host stop, as with a local update
(P2b D6); conversations resume. As built: see "Slice 19 as built (#994)".

**A stranded host.** `skeind update` needs the host to reach the release
download and a service manager to restart it. The fallback is to unpack
the release tarball by hand and restart. A host started by hand just
stops and must be started again. A rotated signing key is covered by the
manual path.

**The accepted cost.** The app auto-updates on its own. An app update
that bumps the protocol makes every remote host "needs update" until
`skeind update` runs there. Release notes must flag protocol bumps.

## The client with N daemons

**Rust side.** A daemon set replaces the single `SwapLink`. For each
daemon, keyed by `daemonId`, the set holds:

- a link;
- a connection state (Figure 3);
- the event subscription, with its `instanceId` and last-seen seq;
- reconnect.

Every forwarder command gains a `daemon` argument. Every forwarded event
payload gains a top-level `daemon` field. Stream forwarders are per
daemon. Daemon-to-client calls (`design.*`, `files.dirty`, capture;
`app/src-tauri/src/socket_calls.rs`) arrive per daemon and are answered
to the daemon that asked. The frontend's event seq watermarks
(`roomsProjection.ts` and the phase mirror) are per daemon. Reconnect per daemon is today's logic: subscribe with `since`,
and on a gap re-read rooms, phase and the mail-held snapshots.

**Slice 10 as built (#985).** The Rust side above exists in
`app/src-tauri/src/daemon_conn/`. #985 itself configured only the local
daemon; since #987 the host list adds the remote ones (see "Slice 12 as
built (#987)").

- `set.rs`: `DaemonSet` is the managed state, with one `Supervisor` per
  daemon. Each has its own swappable link (`swap_link.rs`), connection
  state, event subscription, generation and reconnect.
  `resolve(daemon)` and `link(daemon)` take an optional id. No id is the
  local daemon. An id is the local daemon if that is the id its hello
  reported, else a remote entry, else the error "unknown daemon <id>".
  `add_remote` had no production caller in #985; the host service calls it
  since #987.
- `DaemonKind` (`mod.rs`): `Local` needs the exact build string, may
  start skeind and the tray, and can be stopped and restarted. `Remote {
  daemon_id }` needs only the protocol to match (D4), is never launched,
  has no tray, is refused if its hello reports another daemon id, and
  refuses stop and restart.
- `commands/link.rs`: every daemon-bound forwarder (110) takes an
  optional `daemon` argument through the command argument `DaemonArg`.
  Absent or null means the local daemon, so the webview, which passes
  none yet, is unchanged. `daemon_state`, `daemon_status`, `daemon_stop`,
  `daemon_start` and `daemon_restart` take it too.
- `tagging.rs`: `DaemonTagged` adds a top-level `daemon` field (the
  daemon id) to every event forwarded from a daemon's subscription.
- `socket_calls.rs`: daemon-to-client calls are served per connection,
  with that daemon's id. Pending calls are keyed by (daemon id, call id).
  The `skein://agent-request` payload carries `daemon`, and the webview
  echoes it in `agent_request_complete`.

**Naming deviation.** `skein://daemon-state` and the `daemon_state`
command carry `daemonId` (null until the local daemon's first hello) and
`isLocal`, not `daemon`, beside the unchanged state fields. The
`mismatch` state already has a `daemon` field, the daemon's version, and
a top-level `daemon` would collide with it. Every other event uses
`daemon` as written above.

**Left to later slices.** #987 (done): configuring remote hosts, which is
what calls `add_remote`; see "Slice 12 as built (#987)". The webview's side of #985 (keys, per-daemon
watermarks, `daemon` on every room-bound command) is slice 11, below.

```mermaid
flowchart LR
  W["Webview"] -->|"command, optional daemon"| F["Forwarder (DaemonArg)"]
  F --> S["DaemonSet resolve"]
  S --> L["Supervisor: local"]
  S --> R["Supervisor: remote"]
  L --- LS["link, state, subscription, reconnect"]
  R --- RS["link, state, subscription, reconnect"]
  L <--> K["local skeind"]
  R <--> H["remote skeind"]
  K -->|"events"| T["DaemonTagged adds daemon"]
  H -->|"events"| T
  T --> W
  K -->|"design.*, files.dirty, capture"| C["socket_calls"]
  H -->|"design.*, files.dirty, capture"| C
  C -->|"agent-request with daemon"| W
  W -->|"agent_request_complete, daemon echoed"| C
```

Figure 4: The app's daemon set. Renders "Slice 10 as built (#985)" and
the Rust side of "The client with N daemons"; the text is authoritative
(non-normative). Steps: a command names a daemon (or none, the local one);
the set resolves it to that daemon's supervisor and link; events come
back tagged with the daemon id; a daemon's client call goes to the
webview with its `daemon` and the answer returns to the daemon that
asked. The remote supervisor is created by the host service since #987
(see "Slice 12 as built (#987)").

**Slice 11 as built (#986).** The frontend of the section below exists.
Only the local daemon is configured, so every key still names it.

- `daemonKeys.ts`: branded `DaemonId`, `RoomKey` and `HarnessKey`; the
  runtime form is `<daemonId>/<id>`. `splitRoomKey`, `daemonOfRoom` and
  friends take a key apart, `parseRoomKey` / `parseHarnessKey` check a
  value read from storage or another window, and `harnessKeyOfEvent`
  builds the key an event names (null, with one warning, when it names no
  daemon). `roomKeys.ts` converts between `WireRoom` / `WireHarness` (what
  the daemon sends and commands send back) and the client `Room` /
  `Harness`: those keep the bare wire `id` and gain `key` (a Room also
  `daemon`). A key never reaches the daemon. `localDaemon.ts` remembers
  the local daemon's id from the first `daemon-state` that carries it;
  `resolveLocalDaemonId.ts` asks the shell for it at boot.
- `roomsProjection.ts`: one slot per daemon, each with its own hydrating
  flag, queue and seq watermark. `begin(daemon)` resets that daemon only;
  events queue only between its `begin` and `finish`, and an event from a
  daemon with no slot (never begun) is dropped, because its later load is
  taken after its own `begin` and covers it. An event is read by its top-level
  `daemon`; one with none is dropped with a warning. `roomChanges.ts`
  applies changes to that daemon's rooms only. `phaseMirror.ts` and
  `mailHeldMirror.ts` follow the same rule: records and seqs are per
  key, a snapshot prunes only its own daemon's keys, and an untagged
  event is dropped.
- Commands: every command that acts on a room, a harness or a room's
  folder passes `daemon`, with the bare ids. The daemon-global commands
  (settings, plan usage, the boot snapshots, `db_load_rooms`,
  `rooms_flush`, global todos, CLI versions) and the New-room dialog's
  folder checks still go to the local daemon. A new room is created on
  `createTargetDaemon` (`roomCreateTarget.ts`): the active room's daemon,
  else the local one. Since #990 the New room form picks its own target
  (see "Slice 15 as built (#990)"), and its probes and the worktree write
  follow it.
- The strip: the group key is `<daemon>/<normalized repoRoot>`
  (`roomSegments.ts`), and `roomDrop.ts` refuses a drop across daemons.
- Notifications: toast and OS notification targets carry the daemon
  (`osNotifyClick.ts`, `os_notify.rs`). The Windows toast argument is
  `skein-notify:<daemon>:<room>:<harness>` (`skein-winnotify`
  `launch.rs`); the old two-id form still parses and resolves to the
  local daemon.
- Prefs: `lastActiveRoom`, `designPicks`, `rightPaneTabs`, `dockedDesign`
  and the `liveContext:layout:<key>` items hold keys.
  `prefsKeyMigration.ts` rewrites bare ids to local keys at main-window
  boot, before the first render (`main.tsx`).
- Links: `room_url` / `harness_url` (`agent_api/links.rs`) always emit
  `?daemon=<id>`, then `&harness=`. The app's `OpenTarget::Jump`
  (`open_request/`) carries `daemon`: the link's, else the local daemon's
  id, unchecked in Rust. The frontend builds the key and resolves by it.

**Deviation: the migration.** The design says "migrate once". The code has
no done-marker: each entry is decided on its own. An entry that already
parses as a key is left alone, a bare one is rewritten, and when both a
bare entry and its keyed form exist the keyed one wins and the bare one
is removed. A repeat run changes nothing. When the local daemon's id is
not known at boot the migration is skipped and the next boot catches up.

**Left for later.** Global todos store bare ids with no daemon. Hosts and
pairing are #987 (built, see "Slice 12 as built (#987)"), the strip grouped by host #988, the host picker and
folder browser #990 (built, see "Slice 15 as built (#990)"), the preview tunnel #992.

```mermaid
flowchart LR
  E["Event with daemon"] --> K["Build key from daemon and id"]
  K --> WM["Per-daemon watermark and queue"]
  WM --> ST["Store keyed by RoomKey, HarnessKey"]
  ST --> UI["UI"]
  UI -->|"action on a key"| SP["Split key"]
  SP -->|"daemon, bare id"| FW["Forwarder command"]
  FW -->|"link of that daemon"| D["Daemon"]
  D -->|"event, tagged"| E
```

Figure 5: Keys in the webview. Renders "Slice 11 as built (#986)" and the
frontend side of "The client with N daemons"; the text is authoritative
(non-normative). Steps: (1) a daemon event arrives with its top-level
`daemon` (an untagged one is dropped); (2) the key `<daemon>/<id>` is
built; (3) the event is checked against that daemon's own watermark, or
queued while that daemon loads (dropped when it has no slot); (4) the store holds the record under its
`RoomKey` or `HarnessKey`; (5) the UI renders from the store; (6) a UI
action carries a key, which is split into `daemon` and the bare id; (7)
the forwarder command takes both and the app sends it over that daemon's
link; (8) the daemon's answer returns as the next tagged event.

**Frontend side.** Rooms and harnesses are keyed by `(daemonId, id)`
everywhere, through branded TypeScript key types (`RoomKey`,
`HarnessKey`), so the compiler finds every bare-id site. The local
daemon is keyed by its own `daemonId` too. There is no special "local"
value in keys; an `isLocal` flag lives on the daemon entry.
localStorage prefs that contain a bare room id migrate once to the local
daemon's id.

**Deep links.** `<scheme>://room/<id>` gains `?daemon=<daemonId>`. The
daemon's link builder (`crates/skein-daemon/src/agent_api/links.rs`)
always emits it. A link without it resolves against the local daemon
(D19).

**The room strip.** Rooms of all connected daemons share one strip. The
repo group key becomes `(daemonId, repoRoot)`. Remote rooms carry a host
badge. Room order is per daemon, because each daemon owns its order. The
strip is grouped by host (D13): the local daemon's rooms first, then
each host's rooms in host-list order, each keeping its daemon's own
order. Drag reorders within one host only.

**Host picker.** New room lists the enabled, connected hosts. The
default is the host of the active room. A remote host with no
workspace root is listed but disabled, with the reason "no workspace
root on this host" (D18). A room belongs to
exactly one daemon and never moves.

**Connection states.** Each host is in one state, shown in Figure 3. The
status bar shows a segment only when a host is not connected.

```mermaid
stateDiagram-v2
  [*] --> disabled
  disabled --> connecting: enabled
  connecting --> connected: hello ok
  connecting --> offline: unreachable
  connecting --> refused_revoked: 401
  connecting --> refused_version: protocol differs
  connecting --> refused_certificate: public key changed
  connected --> offline: link lost
  offline --> connecting: backoff 1 to 30 s
  refused_revoked --> connecting: re-paired
  refused_version --> connecting: user retries after skeind update
  refused_certificate --> connecting: re-paired
  connected --> disabled: disabled by user
  offline --> disabled: disabled by user
  connecting --> disabled: disabled by user
  refused_revoked --> disabled: disabled by user
  refused_version --> disabled: disabled by user
  refused_certificate --> disabled: disabled by user
```

Figure 3: A host connection's states in the client. Renders section
"The client with N daemons"; the text is authoritative (non-normative).
Figure 7, in "Slice 14 as built (#989)", draws the states as built.

State meanings:

- disabled: in the list, not connecting. The user can disable a host
  from any other state.
- connecting: a connect or hello is in progress.
- connected: hello ok. Rooms are live.
- offline: unreachable or the link dropped. Rooms are dimmed and a
  backoff timer runs. This is the only state that retries by itself.
- refused-revoked: the host answered 401. Rooms are dimmed with the
  card "revoked". The user must pair again.
- refused-version: needs update, or newer than this app. Rooms are
  dimmed. Nothing is automatic: it leaves the state only when the user
  retries after the host (`skeind update`) or the app was updated.
- refused-certificate: the public key hash is not the pinned one. The
  client never trusts it automatically. The user must pair again.

**Notifications.** Badges, toasts and OS notifications are produced on
the client, per daemon, from the mirrored phase, as today. A client that
is not running gets none. Push is #587.

**Phase inputs from several clients (D15).** P2b left the rule open
("Still open" in [skeind-p2b-design.md](skeind-p2b-design.md)). P3
settles it: a keystroke from any client counts as user input for that
harness, and the focus mute holds while any attached client reports that
harness focused. As built (#983), the "focus mute" is the existing
`MuteInducedOutput` input: a client sends it when its terminal gains or
loses focus, and the daemon ignores that harness's PTY output for 800 ms
so the redraw does not count as activity. The daemon keeps one deadline
per client connection and harness, output is muted while any client's
deadline is live, and a connection's deadlines are dropped when it
closes. Whether a notification is suppressed by window focus is decided
in each client, so a harness left focused on an idle second machine does
not mute notifications on the other clients. This is daemon code (the
`harness_phase` inputs) and has its own small slice (8).

**Settings.** The daemon-backed settings (spawn environment, tool
groups, default agents, context limits) are per daemon. Those panels get
a host selector. UI prefs stay per client.

## Workspaces and the folder browser

**The workspace root.** `--workspace-root <dir>` or the environment
variable `SKEIND_WORKSPACE_ROOT`; the flag wins. Without a root, a
remote client can open existing rooms but cannot create or repoint one.
Such a request is refused with `no_workspace_root`.

**The `workspaces` requests.** A new request group:

- `list` returns the main checkouts under the root. A main checkout is
  a directory whose `.git` is a directory, so worktrees are not listed.
  The scan goes 3 levels deep, is capped at 500 results, and skips
  hidden directories and the default build-output directory names. Each
  entry has a path, a name and the head branch.
- `browse {path}` lists the sub-directories of a folder under the root.
  It serves repoint, a missing folder, and a checkout the scan missed.
  The path is canonicalized and refused outside the root.

`list` also reports whether a workspace root is configured. An absent
root is an answer, not an error, so the New room picker can disable the
host (D18).

**The UI.** A `HostFolderPicker` (workspace list first, "Browse" second)
replaces the native dialog at the three call sites when the room's or
the chosen daemon is remote. The local daemon keeps the native dialog,
so local use is unchanged (D14).

**The New room flow.** Its probes (inspect folder, agent list, worktree
path proposal, default cwd) and its one write (add worktree, which
exists today and creates a worktree and branch on the daemon's host) go
to the chosen daemon. P3 adds no commit, push or merge anywhere (Skein
performs no git mutations). The proposed worktree path
`<repo>-wt/<slug>` must also fall under the root.
Per-folder remembered choices are keyed by `(daemonId, path)`.
`default_cwd` for a remote host is the workspace root. A host with no root
refuses it with `no_workspace_root` (since #1022).

## Host-bound state

`cwd`, `repoRoot`, `cmd`, worktree paths and `lastSize` are values of the
daemon's host. The client displays them and sends them back unchanged.
It never stats, opens, canonicalizes or compares them locally.

For a remote room:

- Terminal file drop is refused with a notice. Upload is out of scope.
- Terminal path links are resolved by a new daemon request and open in
  the room's Files harness, not the OS opener. `files_path_in_room`
  moves to the daemon.
- Open-from-outside and the `skein` CLI shim match only the local
  daemon's rooms.

**The harness-config bundle** comes from the host package (see "Version
skew and updating a host").

**Environment capture on a service-started daemon.** When `$SHELL` is
unset, read the user's login shell from the account database before the
hard-coded fallback. Add tests for an unset `$SHELL` and a start with no
TTY. The tests are slice 9; the live check under systemd and launchd is
slice 18.

**Claude Code login on the host** is the user's: log in once there, or
export the key in the login shell. Skein forwards no credentials. #585
puts this out of scope.

**What needs no change.** The transcript tail, opencode SSE, the
watcher, git, review and the agent API (on the host's `127.0.0.1`)
already run where the harness runs. `create_room` from an agent on a
remote daemon works with no client attached (#734).

## Design preview tunnel

A new plain request, `design.fetch {roomId, path, query, offset}`, is
answered by the same handler the loopback preview route uses. Its path
goes through the same normalization as the loopback route, with a `..`
test. The reply carries the status, the content type, the
total length and at most 1 MiB of body. The forwarder pulls further
chunks by offset.

It is not a stream. A stream would share `MAX_STREAM_BACKLOG` with the
terminal frames, so one large asset could close the whole connection.
Pulling is its own flow control.

The app runs a loopback forwarder, bound to `127.0.0.1`. It mints one
unguessable token per (daemon, room) and serves
`/preview/<token>/...` for remote rooms only. The forwarder maps the
token to (daemon, room) itself, so the room and daemon never come from a
page-chosen path. It also checks that the Host header is its own
loopback address. Each request becomes one or more `design.fetch`
calls. A remote room's iframe points at the forwarder. The local
daemon's preview keeps its direct loopback URL. Screenshot capture is
client-side and unchanged.

The existing loopback preview already answers with
`Access-Control-Allow-Origin: *` (`crates/skein-daemon/src/design/
serve.rs:3`), which is why the per-room tokens matter.

The tunnel shares the connection with terminal frames, but because it
pulls in chunks, large assets compete for the link without being able to
trip the backlog cap (see Risks).

The forwarder is a loopback HTTP server, not a Tauri custom URI scheme
(D20).

## Files and path scope

This is the D1 hygiene, fixed exactly by D12. It has three rules. Local
connections are unchanged by all of them, and no existing request
changes on the wire.

**Rule 1, remote origin.** Every folder or path in a request must,
after canonicalization (one shared function, the same as
`ensure_room_scope`, so symlinks are resolved), lie under a stored
room's folder or under the workspace root. Archived and retired rooms
count as stored rooms. The request families are:

- fs (list, read, write);
- review (pending, accept, reject, discoveryStart);
- reviewSurface;
- git: watchStart, headWatchStart, status, diff, inspectFolder,
  repoIdentity, proposeWorktreePath, addWorktree, restoreWorktree;
- the resume probes;
- `spawnEnv.listHarnessAgents`;
- `harnessEvents` attach.

**Rule 2, remote `CreateRoom` and `RepointRoom`.** The `cwd` and the
`repoRoot` fields inside the client-built room record, and
`RepointRoom`'s parameters, must be under the workspace root,
canonicalized. `AddWorktree`'s client-supplied `worktree_path` and
`repo_path` are checked too, not only the proposed path.

**Rule 3.** `daemon.stop` and `devices.openPairing` are refused for a
remote origin. Nothing could start the daemon again remotely, and a
pairing opens only from the host (D11). Slice 2 owns the
`devices.openPairing` refusal and slice 7 owns the `daemon.stop` one.

**Not restricted, by D1.** `cmd`, the spawn settings and prompts. A
token holder can still run any command as the daemon user.

**Archived and retired rooms** keep counting as scope. Reopen needs
them.

**Tests.** Table tests for: `..`, a shared-prefix sibling (`/srv/work/a`
against `/srv/work/ab`), a nonexistent path, a symlink escape on Unix, a
junction and a directory symlink on Windows, a write through a symlink,
and a relative room cwd. Plus one refusal test per request family in
rule 1 and rule 2, a test that a symlink under the workspace root
pointing outside it is refused for `CreateRoom`, and a test that a local
origin still accepts a folder outside every room.

### On Windows

Looking at a path can itself act: a share path makes Windows contact the
server, and can hand it the user's credentials. So a remote path is checked as
a string before the disk is touched.

```mermaid
flowchart TB
  send["1. Remote client sends a path"] --> root{"2. Workspace-root rule with no root?"}
  root -->|"no"| str{"3. String screen, no disk"}
  str -->|"passes"| lnk{"4. Link screen, part by part"}
  lnk -->|"passes"| res{"5. Resolve to canonical form"}
  res -->|"resolved"| cmp{"6. Inside the allowed folders?"}
  cmp -->|"yes"| run["7. Handler runs"]

  root -->|"yes"| nws["no_workspace_root"]
  str -->|"not a full path"| na["not_absolute"]
  str -->|"device, odd verbatim, other share"| ors["outside_remote_scope"]
  lnk -->|"link to a refused place"| ors
  lnk -->|"cannot walk"| io["not_found or an io code"]
  res -->|"cannot resolve"| io
  cmp -->|"no, scope rule with a root"| ors
  cmp -->|"no, scope rule, no root"| nws
  cmp -->|"no, workspace-root rule"| ows["outside_workspace_root"]
```

Caption: one path of a remote request on Windows. Renders this subsection and
`check_scoped` / `check_root` in `dispatch/remote_scope/`; the text is
authoritative and the figure non-normative.

1. The gate reads the path from a remote request, and builds the scope: the
   workspace root and the stored room folders. Stored folders are not screened,
   because the local user stored them. A review file path is first turned into
   its own key (`not_relative`).
2. A workspace-root path (rule 2) with no root configured is refused
   `no_workspace_root` at once.
3. The string screen (`win_path::pre_disk`). A relative, rooted (`\x`) or
   drive-relative (`C:x`) path is `not_absolute`. A drive path passes. A share
   path (`\\server\share`, `\\?\UNC\...`) passes only under a room folder or
   the root on that share. A device path (`\\.\...`, `//?/...`) and any other
   `\\?\` shape never pass. A `\\?\` name that is empty, `.`, `..` or holds `/`
   never passes, nor does a `..` above the drive or share. These are
   `outside_remote_scope`.
4. The link screen (`win_path::screen_links`) walks the path from its drive or
   share, looking each part up by its literal (`\\?\`) spelling. Each link's
   target is read and screened as in step 3 before anything follows it
   (`outside_remote_scope`), and a raw NT target (`\Device\...`,
   `\GLOBAL??\...`) is refused the same way. A mounted volume is followed as a
   folder. More than 32 links is `unreadable`. A folder name ending in `.` or a
   space in a plain path is `not_found`. The walk ends at the first missing
   part.
5. The path is resolved as on every system: the OS canonicalizes it, or its
   deepest existing ancestor. A new name ending in `.` or a space, or holding a
   separator, is `not_found`, because Windows would use another name.
6. The resolved path is compared part by part, ignoring the `\\?\` prefix and
   ASCII case only (`workspaces::scope::is_under`). Canonicalization keeps the
   prefix on long and device-like names. A path with no drive or share, such as a
   volume GUID, is compared as it is. Rule 1 (the scope rule) allows a room
   folder or the root, else `outside_remote_scope`, or `no_workspace_root` with
   no root. Rule 2 allows the root only, else `outside_workspace_root`.
7. The handler runs once every path of the request has passed.

This is still the D12 hygiene, not a boundary: a token is a login (D1), and the
gap between resolving and using a path is accepted. `workspaces.browse` goes
through the same screen, and leaves out a link entry the screen refuses. One
known limit: a room reached through a link to a share folder above the room is
refused when the path is spelled through the link, because the link's target is
not under a scope root.

## What stays client-local

OS notifications, the clipboard, the opener (for URLs), the app updater,
the `skein` CLI shim, open-from-outside, window state, UI prefs, the
keychain entries and the host list.

## Threat model

**Assets.** The host and its files as the daemon user. Device tokens.
The pairing code. The conversations and review data on the host.

**Trust boundaries.** The overlay network, between client and host. The
host's local socket, between the daemon and the harnesses it runs. The
client's keychain and settings.

| Actor | What they can try | What stops it | Residual risk |
| --- | --- | --- | --- |
| Network attacker off the overlay | Reach the port | The port is only reachable on the overlay; if the bind is wrong, TLS plus the token still hold | None beyond a wrong bind showing a TLS endpoint |
| Another device on the overlay (shared network, compromised peer) | Read traffic, guess a pairing code, connect, open a pairing | Only TLS is visible; a token is needed; the code is 128 random bits, lives 5 minutes and works once; per-address rate limit on `/pair`; a pairing opens only from the host shell (D11) | A peer that already holds a token |
| Pre-auth flood from a peer on the overlay | Hold or flood unauthenticated connections | A TLS handshake timeout and an HTTP header timeout on the listener, a cap on concurrent unauthenticated connections, the `/pair` rate limit | Brief slowdown while a flood lasts |
| Man in the middle at first pairing | Substitute a certificate | The public key hash comes from the host's own terminal inside the pairing string | A user who pastes a string from an untrusted place |
| Lost or stolen paired device | Use the stored token, revoke the other devices | The token is in the OS keychain; revoke closes live connections; a stolen device cannot mint devices (D11) | Until revoked it is a login (D1); it can lock the others out until someone runs the host command (D11) |
| Any paired device revokes the others | Lock out the owner's other devices | Accepted under D11; the host command restores access | Lockout until someone runs the host command |
| Leaked token | Connect as the device | Never logged; sent only in the Authorization header over TLS; the daemon stores a hash, so a copied database yields no tokens | The leaked token works until revoked |
| Compromised or malicious daemon, against the client | Send commands, paths, markup | The client never executes host-supplied commands, never touches local files from host paths, draws only the VT-subset frames, shows the preview in the sandboxed iframe and sanitizes Markdown as today | The links and text it displays |
| An agent harness on the host (same user) | Reach the local socket and the database, run `skeind pair` | Nothing new: this is today's accepted local risk | The pairing command widens it by one step. Sandboxing is the later runtime phase of epic #575 |
| A harness on the host (same user) reads the TLS private key | Impersonate the host and capture device tokens | Nothing new: the same class as the same-user risk above; the key file is owner-only | Not solved in P3 |
| Denial of service by a token holder | Flood or hold connections | The frame and hello caps, 256 requests in flight, the backlog cap, and a per-device connection cap added in P3 | A token holder can still use the host's CPU through harnesses (D1) |

**Non-goals.** Multi-user hosts. Protecting the host from its own token
holders. Hardening the overlay itself.

## Proposed decisions not put to the user

One item is parked. Everything else was put to Stefan and is D1 to D20.

- Parked: a WebSocket ping every 20 s from both sides, a peer silent
  for 60 s dropped, and reconnect backoff from 1 s to 30 s with jitter
  (as built: no jitter; see Slice 20 as built).
  No alternative was costed. The values are starting points, to be
  confirmed by measurement in the acceptance pass (slice 20). The check
  happened; see "Slice 20 as built (#995)" for what it measured.

## Slices

Each slice is one room and one child issue of #585. They are numbered in
build order: no dependency points at a later number, except slice 20,
which depends on all.

**Wire versions.** Slice 1 bumps `PROTO_VERSION` to 13 for `daemonId`
and `hostName`. Each later slice that adds or changes a request, reply
or event bumps it again in that slice, with golden tests: slice 2 (the
`devices` group), slice 6 (the `workspaces` group), slice 16 (the
terminal path resolve request) and slice 17 (`design.fetch`). No other
slice changes the wire.

**Parallelism.** Slices 6, 8 and 9 have no dependency and can run beside
1 to 5. Slices 10 and 11 can run beside 2 to 5, because slice 10 needs
only slice 1. After slice 12 (hosts), slices 13 to 17 are independent of
each other except where a dependency says otherwise.

1. **Persistent daemon id in the hello (PROTO_VERSION 13) (#976).**
   Scope: create a `daemonId` (UUID v4) once in the data dir, return it
   in `HelloReply::Ok` next to `instanceId` with a display `hostName`,
   show it in the daemon status, bump `PROTO_VERSION` to 13.
   Depends on: none.
   Acceptance:
   - the id survives a restart and `instanceId` still changes per run;
   - the golden wire tests are updated.
2. **Device store and pairing, daemon side (#977).**
   Scope: the `devices` table (id, name, token hash, created, last used,
   optional expiry, revoked-at); the token mint (256 random bits, stored
   as a SHA-256 hash) and lookup by hash; the pairing code lifecycle
   (128 random bits, 5 minutes, single use, one open pairing at a time);
   the `devices` request group (`openPairing`, `list`, `revoke`;
   PROTO_VERSION bump with golden tests); a connection origin value on
   the dispatch context (no default; local callers name `Local`, slice 3 sets `Remote`);
   `skeind pair` and `skeind devices` over the local socket as a `cli`
   client, finding the daemon by flags or environment variables (D16);
   the expiry check function; generate the key pair and self-signed
   certificate in the data dir (key file owner-only), reused
   afterwards, so the pairing string printed by `skeind pair` can carry
   the key hash. No network yet.
   Depends on: 1.
   Acceptance: tests for token issue, revoke and expiry, a single-use
   code, a new pairing voiding the old one, and `devices.openPairing`
   refused for a non-local origin (origin injected in the test); the key survives a restart; the
   pairing string carries its hash.
3. **Network listener (#978).**
   Scope: `--listen <addr:port>` (off by default; a warning for an
   unspecified address); loading the key and certificate from slice 2 for
   the TLS listener; the `/ws`
   upgrade with bearer auth (401 before any frame is parsed); the
   byte-stream adapter into `serve_connection` (it is `pub(super)` in
   `transport/`, so the listener lives in that module), chunking writes
   under the message size limit (D9); the connection origin set to
   `Remote { deviceId }`; keepalive (the starting values from
   "Transport"); the pre-auth
   limits: a TLS handshake timeout, an HTTP header timeout and a cap on
   concurrent unauthenticated connections; `skeind pair` erroring when
   the daemon runs without `--listen`.
   Depends on: 2.
   Acceptance: integration tests with a raw WebSocket test client; a bad
   token gets 401; the version mismatch refusal over `wss`; a frame
   larger than one message round-trips.
4. **Pairing over the network and live revocation (#979).**
   Scope: `POST /pair` on the same port; the per-device connection
   registry; revoke and the expiry sweep closing live connections; the
   rate limit on failed `/pair` calls and failed upgrades per source
   address with a growing delay; the per-device connection cap; tokens
   and codes never logged.
   Depends on: 3.
   Acceptance: a revoked token is refused on the next connect and its
   open connection is closed; an expired token's live connection is
   closed by the sweep; a rate limit test.
5. **skein-client remote endpoint (#980).**
   Scope: `Endpoint::Remote` (`Client::connect` matches on `Endpoint`
   today, so it changes); the pinned-key TLS connect with a custom
   rustls verifier (public key only, no name or date checks); the
   `/pair` call; ping; the same `Client` API.
   Depends on: 4.
   Acceptance: client-to-daemon tests over loopback `wss`; a wrong key
   is refused.
6. **Workspace root and `workspaces` requests (#981).**
   Scope: `--workspace-root` and `SKEIND_WORKSPACE_ROOT` (the flag wins);
   the `workspaces` request group with `list` (main checkouts, 3 levels,
   500 results, hidden and build-output directories skipped) and
   `browse {path}` (sub-directories, refused outside the root);
   `list` also reports whether a workspace root is configured (an absent
   root is an answer, not an error), so the New room picker can disable
   the host (D18); PROTO_VERSION bump with golden tests.
   Depends on: none.
   Acceptance: list and browse tests, including refusal outside the
   root; list on a host with no root reports no root.
7. **Remote path rules (D12) and the traversal tests (#982).**
   Scope: rules 1 to 3 of "Files and path scope", for a remote origin
   only: the shared canonicalizing check over every request family of
   rule 1; the root check on the `cwd` and `repoRoot` of `CreateRoom` and
   `RepointRoom` and on `AddWorktree`'s `worktree_path` and `repo_path`;
   the `no_workspace_root` refusal when there is no root; `daemon.stop`
   refused for a remote origin (the `devices.openPairing` refusal is
   slice 2's).
   Depends on: 3 (origin), 6 (root).
   Acceptance: the test list in "Files and path scope", including the
   symlink under the root refused for `CreateRoom` and a local origin
   still accepting a folder outside every room.
8. **Phase inputs from several clients (D15) (#983).**
   Scope: in the daemon's `harness_phase` inputs, a keystroke from any
   client counts as user input for that harness, and the focus mute holds
   while any attached client reports that harness focused; a client's
   focus is dropped when it disconnects. No wire change.
   Depends on: none.
   Acceptance: tests with two attached clients for both rules, and for
   the mute ending when the focused client disconnects.
9. **Login-shell capture for a service-started daemon (#984).**
   Scope: when `$SHELL` is unset, read the user's login shell from the
   account database before the hard-coded fallback
   (`crates/skein-daemon/src/pty/probe.rs`, `spawn_env.rs`).
   Depends on: none.
   Acceptance: tests for an unset `$SHELL` and for a start with no TTY.
10. **App daemon set (Rust) (#985).**
    Scope: N links keyed by `daemonId` replace the single `SwapLink`; a
    `daemon` argument on every forwarder; a top-level `daemon` field on
    forwarded events; per-daemon connection state, event subscription,
    seq and reconnect; daemon-to-client calls (`design.*`, `files.dirty`,
    capture) answered to the daemon that asked; the build-string
    relaxation for a remote daemon (only the protocol must match). Only
    the local daemon is configured.
    Depends on: 1.
    Acceptance: the existing app tests pass; a test with two fake
    daemons routes requests, events and client-call replies by daemon; a
    remote daemon with a different build string and the same protocol is
    adopted; the local daemon keeps the exact build rule.
11. **Frontend keys by (daemon, id) (#986).**
    Scope: branded key types (`RoomKey`, `HarnessKey`) across the stores,
    per-daemon event seq watermarks (`roomsProjection.ts`, the phase
    mirror), notifications produced per daemon from the mirrored phase,
    the one-time migration of prefs holding a bare room id to the local
    daemon's id, deep links with `?daemon=<daemonId>` (`room_url` in
    `agent_api/links.rs` gains the daemon id; a link without it resolves
    against the local daemon).
    Depends on: 10.
    Acceptance: vitest with two daemons holding the same room and harness
    ids: shown, opened and routed separately.
12. **Hosts: list, pairing and connection (#987).**
    Scope: Settings, Hosts: add by address and port, the pairing UI (paste
    the string, device name), the host entry in the app's settings,
    keychain storage under the `daemonId` (`keyring`, refusing with a
    message when no secret service exists), enable and disable hosts, and
    connect to remote daemons using slice 10's reconnect, a host selector
    on the daemon-backed settings panels.
    Depends on: 5, 11.
    Acceptance: pair and connect end to end against a real second
    daemon; the token is in the keychain and in no file.
13. **Remote rooms in the strip and the devices UI (#988).**
    Scope: the strip grouped by host (D13): local rooms first, then each
    host in host-list order, each keeping its daemon's own order, drag
    within one host only; the repo group key `(daemonId, repoRoot)`; the
    host badge; the devices list and revoke UI (any device revokes any
    device, D11).
    Depends on: 12.
    Acceptance: rooms of two hosts show in the documented order; list and
    revoke work end to end, and a revoked device's connection closes.
14. **Host states and offline rooms (#989).**
    Scope: the states of Figure 3, including disabled and the user retry
    out of refused-version; the D6 room-list cache and the dimmed rooms
    with cards (offline, revoked, needs update, newer than this app,
    certificate changed); the status bar segment; the mismatch card
    wording with both versions and the host command; sign-off never read
    from the cache.
    Depends on: 12.
    Acceptance: each state is reached and shown in a test; an incompatible
    `proto_version` shows the documented card; sign-off is never shown
    from the cache.
15. **Host picker and folder browser (#990).**
    Scope: the New room host picker (a host with no workspace root listed
    but disabled), `HostFolderPicker` at the three call sites (remote
    only, D14), the probes and the one worktree write sent to the chosen
    daemon, the proposed worktree path under the root, `default_cwd` as
    the root, per-`(daemonId, path)` remembered choices.
    Depends on: 6, 12.
    Acceptance: a room is created against a workspace on another host;
    terminal, feed, review and files work in it.
16. **Remote gating of client-local path features (#991).**
    Scope: file drop refused with a notice for a remote room; terminal
    path links resolved by a new daemon request (PROTO_VERSION bump with
    golden tests) and opened in the room's Files harness;
    `files_path_in_room` moves to the daemon; the OS opener,
    open-from-outside and the `skein` CLI shim limited to local rooms.
    Depends on: 12.
    Acceptance: tests for each refusal and for the resolve request; local
    rooms behave as before.
17. **Design preview tunnel (#992).**
    Scope: `design.fetch {roomId, path, query, offset}` (PROTO_VERSION
    bump with golden tests), the same path normalization as the loopback
    route with a `..` test, the reply of at most 1 MiB; the app
    forwarder with one token per (daemon, room), the token-to-room map
    and the Host header check.
    Depends on: 12.
    Acceptance: a remote room's design preview renders in the iframe;
    an asset larger than one chunk loads; a path with `..` is refused.
18. **Standalone host package and service start (#993).**
    Scope: the `skeind-<version>-<os>-<arch>.tar.gz` artifact from
    `release.yml` for Linux and macOS, signed with the updater's key,
    holding `skeind`, the `harness-config/` bundle and the unit
    templates; the systemd unit and launchd plist; the host setup guide,
    including the D16 variables and Claude Code login on the host.
    Depends on: 3, 9.
    Acceptance: a daemon started by systemd and by launchd finds
    `claude` and `opencode` (live check of environment capture under
    both service managers).
19. **`skeind update` with the signature check and the manual fallback
    (#994).**
    Scope: `skeind update [--version X]` downloads the artifact, verifies
    the signature against the embedded public key, replaces the binary
    and the bundle and exits so the service manager restarts it; the
    documented manual fallback for a stranded host. It finds the daemon
    by `--identifier` and `--data-dir` or `SKEIND_IDENTIFIER` and
    `SKEIND_DATA_DIR` (D16), and fails with the "no daemon found" error
    when none runs.
    Depends on: 18.
    Acceptance: a host one version behind is updated by the command and
    returns to connected; a bad signature is refused.
20. **Acceptance pass and docs (#995).**
    Scope: the live checklist over two hosts for every #585 acceptance
    line, including one-hop resize; the user doc `docs/remote-mode.md`
    with the release notes rule for protocol bumps; the CLAUDE.md sync;
    backlog entries (local echo prediction, compression, headless
    Windows host, upload on file drop, client-triggered update); confirm
    the keepalive and reconnect numbers (20 s ping, 60 s drop, backoff
    1 s to 30 s with jitter (as built: no jitter; see Slice 20 as built))
    by measurement over a real overlay link
    and change them if they do not hold.
    Depends on: all.
    Acceptance: every acceptance line of #585 is checked and recorded,
    and the keepalive and reconnect numbers are confirmed or changed.

## Risks

- **Protocol bumps strand hosts until updated (D4).** Mitigation:
  release notes flag protocol bumps and the card names the command.
- **Key rotation forces re-pairing.** Mitigation: it is rare and
  explicit; the state is refused-certificate, never a silent trust.
- **Several protocol bumps while P3 is built.** The devices group, the
  workspaces group, the terminal path resolve request and `design.fetch`
  each bump `PROTO_VERSION` in their slice (2, 6, 16 and 17), so a host
  must be updated in step with the app.
- **Keychain availability.** A Linux desktop with no secret service
  cannot store a token. The client refuses with a clear message and
  never writes a plaintext file. This is an open risk: a later issue may
  need another store.
- **Slices 10 and 11 are wide.** They touch about 100 commands and about
  30 stores. Mitigation: mechanical work, branded key types so the
  compiler finds the sites, and the old behaviour as the test baseline.
- **Large preview assets compete for the link.** They cannot trip the
  backlog cap, because `design.fetch` is pulled in chunks of at most
  1 MiB, not streamed.
- **Environment capture under launchd and systemd is unverified** until
  slice 18's live check.
- **An agent on the host can pair a device.** It can run `skeind pair`
  as the same user. Today's local risk, widened by one step. Sandboxing
  is the later runtime phase of epic #575.

## Acceptance mapping

| #585 acceptance item | Satisfied by |
| --- | --- |
| A client on one machine creates a room against a workspace on another host and works in it: terminal, feed, review, files, design preview | Slices 12, 15 and 17 (host, room creation, preview), with 3 and 7 under them; checked live in 20 |
| A client connected to two daemons that hold rooms with the same id shows, opens and routes both correctly | Slices 10 and 11 (a Rust test with two fake daemons; vitest with the same ids), and 13 for the strip |
| A remote harness's Claude JSONL and opencode SSE are tailed on the daemon's host, and the client receives events, not only PTY bytes | "Host-bound state": no change needed; slices 3 and 10 carry the events over the link; live check in 20 |
| Harnesses spawned by a remote skeind find `claude` and `opencode` via the daemon host's login-shell env, even when the daemon was started non-interactively | Slices 9 (unset `$SHELL`, no-TTY tests) and 18 (live check under systemd and launchd) |
| Resizing in the client reaches the remote TUI in one hop, with last-active-client sizing | No new code: last-active-client sizing is built (see [skeind-terminal-design.md](skeind-terminal-design.md)). A live check in slice 20 |
| The review pane for a remote room reads the worktree, watcher and git on the daemon's host | Slices 7 (rule 1 binds each request to a stored room or the root) and 15 (a room created against a remote workspace); live check in 20 |
| A remote harness calls review tools and mail and receives nudges via the agent API on its own host's 127.0.0.1 | "Host-bound state": no change needed; live check in 20 |
| A revoked device token is refused on the next request and its open connection is closed | Slice 4 (the connection registry, the sweep and the integration test); slice 13 for the revoke UI; slice 14 for the "revoked" card |
| A client with an incompatible `proto_version` gets the documented outcome | Slices 3 (the refusal over `wss`), 10 (the remote build-string rule) and 14 (the states and the needs-update card) |
| Tests cover token issue, revoke, expiry and the fs scope against `..` and symlink escapes | Slices 2 and 4 (issue, revoke, expiry) and slice 7 (traversal tests) |
| `cargo test --workspace`, `cargo test --manifest-path app/src-tauri/Cargo.toml` and `cd app && npm test` pass | Every slice |

Each Scope bullet of #585 maps to a section of this doc and to slices:

| #585 scope bullet | Section | Slices |
| --- | --- | --- |
| WebSocket transport over a private overlay network | Transport, D2 | 3, 5 |
| Per-device revocable tokens | Device tokens and pairing, D1, D3 | 2, 4, 12, 13 |
| Version skew | Version skew and updating a host, D4 | 10, 14, 19 |
| Host picker; N daemon connections with reconnect and last-seen seq | The client with N daemons, D5, D6 | 10, 12, 14, 15 |
| Client keys rooms by `(daemon id, room id)` | The client with N daemons, Transport (daemon identity) | 1, 11 |
| `list_workspaces` | Workspaces and the folder browser | 6 |
| Folder picker replacement | Workspaces and the folder browser | 15 |
| Harness-config bundle shipped with the daemon | Version skew and updating a host, Host-bound state, D8 | 18 |
| Design preview reachability | Design preview tunnel, D7 | 17 |
| Host-bound state | Host-bound state | 9, 16 |
| Client-local things stay client-local | What stays client-local | 16 |
| Files harness and `fs.rs` reachable by a remote client | Files and path scope, D1 | 7 |

## Slice 2 as built (#977)

The daemon can now mint device tokens, open a pairing and list and revoke
devices. Nothing listens on the network yet. `PROTO_VERSION` is 14.

### Where it lives

- `skein-proto` `request/devices.rs`: the `devices` group, with
  `openPairing {name?, expiresInSecs?}`, `list` and `revoke {deviceId}`.
  `devices.rs` holds the replies (`PairingOpened {pairing, expiresMs,
  keyHash}`, `DeviceEntry`, `DeviceList`) and `format_pairing_string` and
  `parse_pairing_string`. `PairingOpened` prints its pairing as redacted
  in `Debug`.
- `skein-daemon` `devices/`: `Devices`. A token is 256 random bits and
  only its SHA-256 is stored. The lookup is by hash. The open pairing
  lives in memory only: a 128 bit code, 5 minutes, single use, one open
  at a time (a new one voids the old one). Only the code's hash is kept,
  and it is compared in constant time.
- `skein-daemon` `db/devices.rs`: the `devices` table. It is excluded
  from the db snapshots, so a restored snapshot cannot bring back a
  device revoked since.
- `skein-daemon` `tls_identity/`: `TlsIdentity::load_or_create` makes an
  ECDSA key and a self-signed certificate the first time `openPairing`
  needs them. The files are `<data_dir>/tls/skeind-key.pem` and
  `<data_dir>/tls/skeind-cert.pem`. The key file is owner-only
  (`skein-pipe` `create_owner_only_file` and `file_is_owner_only` on
  Windows, mode 0600 elsewhere). The Windows check compares accounts by
  SID, so one Windows writes as an alias (SYSTEM, say) passes for its own
  file. The key hash is the SHA-256 of the
  certificate's public key (SPKI), lowercase hex.
- `skein-daemon` `dispatch/context.rs`: `ConnectionOrigin`
  (`Local` or `Remote {device_id}`), `RequestContext` and
  `Dispatcher::dispatch_with`. The origin has no default: a context is
  built with `RequestContext::local` or `RequestContext::remote`.
  `dispatch` and `dispatch_from` are the local-socket entry points and use
  `Local`; slice 3 must pass `Remote` through `dispatch_with`.
- `skein-daemon` `dispatch/devices.rs`: the three commands.
- `skeind` `cli/`: `skeind pair [--name <device>] [--expires <duration>]`,
  `skeind devices` and `skeind devices revoke <id>`. They connect to the
  local socket through `skein-client` (now a normal dependency of
  `skeind`) and find the daemon as in D16.

### The pairing string

`skeinpair1.<code>.<key hash>`. The code is URL-safe base64 characters
(letters, digits, `_`, `-`). The key hash is 64 lowercase hex characters.
`parse_pairing_string` ignores surrounding whitespace and accepts nothing
but this shape.

`skeind pair` prints the string alone on stdout. Before it asks the daemon
for a pairing it checks that stdout can deliver the string. A closed stdout
or the null device is refused with exit code 1, so no pairing is opened and
an earlier one is not voided. A failed write also exits 1.

### Refusals

- `local_only`: `openPairing` from a non-local origin. It is checked
  before any key is made or pairing opened.
- `unknown_device`: `revoke` of an id that does not exist. Revoking a
  revoked device succeeds and keeps its first revoke time.
- `invalid_name`: a name that is empty, longer than 64 characters or
  holds a control character or an invisible or bidirectional format
  character (such as U+200B or U+202E).
- `invalid_expiry`: `expiresInSecs` of 0 or more than 10 years.
- `tls_identity_unavailable: <cause>`: the key or certificate could not be
  loaded or made. The open pairing is not voided in that case.

### Redeeming

`Devices::redeem` is not reachable from the wire yet (done in slice 4,
below: `/pair` calls it). Its rules:

- A wrong code does not consume the pairing.
- An expired pairing is cleared and refused.
- A correct code with an invalid client name is refused before the code is
  spent.
- The name given at `openPairing` wins over the client's. Without either,
  the device is named `device`.
- After the checks the pairing is spent, even if storing the device fails.
- `--expires` is the lifetime of the device token, counted from the
  redeem. It is not the lifetime of the code, which is always 5 minutes.

A bad name or expiry in `openPairing` is refused before any key is created.

`list` marks the row of the caller's own device (`own`), which no caller
can be yet. `revoke` is allowed from any origin (D11).

### Left for later

- The network listener and the `/pair` endpoint (#978, #979) (done in
  slices 3 and 4).
- Closing live connections on revoke and expiry. `connections` in a
  `DeviceEntry` is always 0 until the per-device registry exists (#979)
  (done in slice 4, below).
- The `skeind pair` error when the daemon runs without `--listen`. No
  `--listen` exists yet, so the command opens a pairing regardless.
- Any UI.

## Slice 3 as built (#978)

skeind can now listen on a TCP port, serve TLS and upgrade `GET /ws` to a
WebSocket for a paired device. The connection runs the ordinary frame
protocol with origin `Remote {device_id}`. `PROTO_VERSION` is still 14: no
request, reply, event or frame changed shape, only the carrier is new.

### Where it lives

- `skein-daemon` `transport/net/`, re-exported from `transport` as
  `NetListener`, `ClaimedNet`, `NetConfig`, `NetLimits` and `server_config`:
  - `tls.rs`: `server_config`, the rustls `ServerConfig`.
  - `listener.rs`: `NetListener::bind` (returns a `ClaimedNet`),
    `ClaimedNet::attach`, `NetListener::serve_until`, the accept loop, the
    unauthenticated slot (`Slot`) and the per-connection task.
  - `upgrade.rs`: the axum router, the token check and the upgrade.
  - `ws_stream.rs`: `pump`, the WebSocket as a byte stream.
  - `mod.rs`: `NetLimits` and `MAX_WS_MESSAGE`. `net/tests.rs` holds the
    listener tests, `transport/tests/origin.rs` the origin tests.
- `skein-daemon` `transport/connection.rs`: `serve_connection` now takes the
  origin as a third argument. There is no default: the local socket passes
  `Local` and the upgrade passes `Remote`.
- `skein-daemon` `transport/mod.rs`: `DaemonLink::request_with` and
  `request_now_with` (below).
- `skein-daemon` `daemon.rs`: `Daemon.listen` and `Daemon::with_listen`;
  `Dispatcher::from_daemon` copies it.
- `skeind` `net.rs`: `prepare` (bind and key), `PreparedNet::serve` and
  `NetServer::close`; `args.rs`, `run.rs` and `shutdown.rs` wire it in.

### `--listen`

`--listen <addr:port>` is a flag only: there is no environment variable and
no default. It takes an IPv4 or IPv6 `SocketAddr` (`100.64.0.5:7443`,
`[::1]:7443`); a bare port, a host name or a repeated flag is refused at
parse time. `net::prepare` runs in `run` after the local socket is claimed
and before the daemon is built. It binds the port, then loads or creates the
TLS identity under the data dir and builds the TLS configuration. A busy
port, an unusable address or an unusable identity ends the start with an
error naming the address, so the daemon is never half listening. Port 0 is
allowed; the address actually bound is what `with_listen` records. An
unspecified bound address (`0.0.0.0`, `[::]`) logs a warning that skeind is
listening on every interface and that the address should be the private
overlay network's. The start also logs the address and the key hash (public;
the key never).

### TLS

`server_config` names the ring provider explicitly (no process default is
needed), enables TLS 1.3 and 1.2, requires no client certificate and
offers ALPN `http/1.1` only. The certificate and key are the slice 2
`TlsIdentity`.

### Routing and the upgrade

Only `GET /ws` is served. Any other path gets 404 with no authentication
step, and so does any method but GET on `/ws`. `POST /pair` is therefore 404
until #979 (served since slice 4, below). Each connection serves one HTTP request (`keep_alive(false)`),
so an unauthenticated peer cannot keep a connection by collecting 401s.

The order on `/ws`:

1. The method must be GET, else 404.
2. `Authorization: Bearer <token>` is read: the scheme is compared without
   case, one space, a non-empty token. A missing or malformed header is
   401.
3. `Devices::authenticate` runs on a blocking thread (sqlite). Unknown,
   revoked and expired are 401. An internal error, or a blocking task that
   did not finish, is 500 and is logged as an error.
4. The token is good: the unauthenticated slot is freed. A request that is
   not a WebSocket upgrade is then answered with axum's own rejection
   (400 in the case of a plain GET).
5. The upgrade is accepted, with the message and frame limit set.

Every 401 is the same: `WWW-Authenticate: Bearer` and an empty body, never
the cause. The cause (`missing`, `unknown`, `revoked` or `expired`) goes to
the log only, with the peer address, as a warning. An accepted connection
logs the peer and the device id at the start and at the end. The token and
the `Authorization` header are never logged; the handler state has no
`Debug` so it cannot print by accident.

### The byte stream

After the upgrade, `serve_connection` runs on one end of a
`tokio::io::duplex` pipe and `pump` moves bytes between the other end and
the WebSocket. One setting, `write_chunk` (default 64 KiB), is both the
capacity of the pipe each way and the most bytes one outgoing binary message
carries: the pump reads the pipe in pieces of at most that size and sends
each as one message. It is used as `write_chunk.clamp(1, MAX_WS_MESSAGE)`
(`NetLimits::chunk`), so never above the 4 MiB incoming cap, which a peer
running the same limits would enforce. Incoming, binary messages are written to the pipe whatever their
boundaries. The server accepts a message or frame of at most 4 MiB
(`MAX_WS_MESSAGE`), far below the protocol's 64 MiB `MAX_FRAME_LEN`; a
protocol frame larger than a message spans several. A Text message is closed
with code 1003 ("binary only"). Backpressure holds both ways because the
pipe is bounded. When either side ends, the pump sends a Close (bounded to
2 s) and drops its pipe end, so `serve_connection` sees EOF and cleans up as
for a local socket.

### Keepalive

The server pings every 20 s (`ping_interval`) and drops a peer from which
nothing arrived for 60 s (`silence_timeout`). Data, ping and pong all
restart the silence clock. Known limit: the clock restarts only when a whole
WebSocket message has been received, so a peer sending one very large
message slowly can be dropped as silent mid-message. Every send to the
WebSocket (data, ping, close) is bounded by the same `silence_timeout`: a peer
that keeps pinging but accepts no bytes for that long fills its TCP window and
is dropped like a silent one. The pump also ends with the connection: when
`serve_connection` ends first (a backlog overrun, say), the pump gets the 2 s
close grace and is then dropped, closing the socket, so a stalled peer cannot
hold the connection open.

### Pre-auth limits

These are starting values the design left open (`NetLimits::default`).
Stefan confirmed 10 s, 10 s and 64 on 2026-12-17 as the values to ship, still
subject to measurement:

| Limit | Value |
|---|---|
| `tls_handshake_timeout` | 10 s |
| `http_header_timeout` | 10 s, from the end of the handshake, for the complete request head whether the peer is silent or trickles bytes; once the handler has run, the response gets the same time again |
| `max_unauthenticated` | 64 |

The slot is taken at TCP accept, before the TLS handshake. Over the cap, the
connection is closed at once with a warning. The slot is freed when the token
is accepted (step 4 above) or when the connection task ends, whichever comes
first. A connection still before its token when the daemon stops is dropped.

### Shutdown

`skeind` closes the network listener at the same point as the local socket
and awaits both. `serve_until` stops accepting, fires the shared close on
every live connection and waits for them, bounded by the local socket's
flush time plus 0.5 s.

### The connection origin

`DaemonLink` gained `request_with` and `request_now_with`, which take the
whole `RequestContext` (client id and origin). The defaults fail closed: a
local context goes to the older `request_from`, `request`, `request_now_from`
or `request_now`; a remote one is refused `remote_unsupported` without
reaching them, so a link that knows nothing of origins never runs a remote
request as local. `InProcessLink` overrides both and calls
`Dispatcher::dispatch_with`. `serve_connection` builds the context once per
request from the connection's origin. Remote connections register their hello
capabilities like local ones, by decision (a device token is a full login).
The app itself advertises none to a remote daemon (slice 12), so no design,
capture or files call is routed to it.

### `not_listening`

`devices.openPairing` is refused `not_listening` when the daemon was built
without `with_listen`. The order is `local_only`, then `not_listening`, then
the name and expiry checks, all before any key is made, so a daemon without
`--listen` creates no TLS key. `skeind pair` prints "the daemon is not
listening for other devices; start skeind with `--listen <addr:port>` before
pairing" and exits 1 like the other refusals.

### Dependencies

`skein-daemon`: axum with `ws`, `hyper` (http1, server), `hyper-util`
(tokio, service), `tokio-rustls` (ring, tls12), rustls with `std` and
`tls12`, and `futures-util` with `sink`. The dev-dependency
`tokio-tungstenite` is the tests' WebSocket client. `skeind` gains `rustls`.

### Differences from the sections above

- "Transport" says the adapter chunks writes under the WebSocket message
  limit; as built one setting, `write_chunk` (64 KiB default, clamped to the
  4 MiB incoming cap), is both the pipe size and the largest outgoing
  message, and the server accepts 4 MiB messages, not tungstenite's default.
- The 401 body and the 400, 404 and 500 answers were not named there.
- "Pre-auth limits" lists the `/pair` rate limit; it is slice 4 (built, below).

### Left for later

- `POST /pair` and the pairing rate limit (#979) (done in slice 4, below).
- The per-device connection registry, closing live connections on revoke
  and expiry, the rate limit on failed upgrades and the per-device
  connection cap (#979). An open connection of a device revoked afterwards
  stays open until it ends (done in slice 4: it is now closed).
- The client side and key-only pinning (#980). (done in slice 5, below)
- The app never passes `--listen` when it starts skeind, so only a skeind
  started by hand or by a service listens.

## Slice 4 as built (#979)

A device can now pair over the network, and a revoke or an expiry closes
the device's live connections. A failure limiter and a per-device cap bound
what a peer can do before and after it has a token. `PROTO_VERSION` is still
14: `POST /pair` is an HTTP body, not a frame, request or reply of the socket
protocol, so no type of the socket protocol changed shape.

### Where it lives

- `skein-proto` `devices.rs`: `PairRequest {code, deviceName?}` and
  `PairResponse {deviceId, token, daemonId, hostName}`, the two JSON bodies of
  `POST /pair`. Both print the code or token as redacted in `Debug`.
- `skein-daemon` `devices/connections.rs`: the connection registry
  (`ConnectionRegistry`, `ConnectionGuard`, `CloseReason`, `RegisterRefusal`).
  `devices/mod.rs` exposes it as `Devices::register_connection`,
  `connection_count` and `close_expired`, and `revoke` fires it.
- `skein-daemon` `dispatch/devices.rs`: `list` fills `connections` from
  `connection_count`.
- `skein-daemon` `transport/net/`:
  - `pair.rs`: `POST /pair`.
  - `rate_limit.rs`: `RateLimiter`, the per-address failure limiter.
  - `refusal.rs`: the 401, the rate limit 429 and the cap 429.
  - `upgrade.rs`: the router (`/ws` and `/pair`), the limiter check, the
    registration and the stop signal of an upgraded connection.
  - `listener.rs`: one limiter per listener, the expiry sweep inside
    `serve_until`, and the per-address share of the unauthenticated slots
    (`Unauth`, the counts; `Slot`, one place taken from both counts).
  - `ws_stream.rs`: `pump` takes a stop future and closes with 1008.
  - `mod.rs`: the new `NetLimits` fields: `rate_base_delay`,
    `rate_max_delay`, `rate_forget_after`, `rate_max_tracked`,
    `max_connections_per_device`, `expiry_sweep_interval` and
    `max_unauthenticated_per_address`.

### The connection registry

One mutex guards the whole state: the live connections of each device, and
the set of device ids revoked in this process. `register_connection` makes a
`ConnectionGuard` for one connection. Dropping the guard removes the
connection. The guard holds a watch channel; `closed()` resolves with
`Revoked` or `Expired` when the connection must close, and at once if it
already must. The first reason stays.

The upgrade drops the guard only after `serve_connection` and the pump have
both ended. `devices.list` therefore counts a connection until it has fully
ended, not until the close was sent. `connections` in a `DeviceEntry` is real
now.

### Revoke

`Devices::revoke` writes the db row first. Only then does it set the revoked
marker and fire every live connection of the device, in one critical section
of the registry lock. `register_connection` checks the marker under the same
lock. The race to close is a connection that has looked its token up and has
not registered yet. Every interleaving ends the same way:

- Registered before the critical section: fired by it.
- Registered after: finds the marker and is refused (401, as a revoked token).
- Looked up after the db write: the lookup says revoked (401).

The marker lives for the process and is never cleared; it holds one id per
revoked device. After a restart no marker exists and the db row answers, so a
revoked token is still refused at the lookup. Revoking an unknown device
changes nothing. Revoking a revoked device fires its connections again, which
is harmless: the first reason stays.

### Expiry

A token's expiry is fixed at pairing. The upgrade passes it from the lookup
(`TokenCheck::Active.expires_ms`) to the registration, so the registry knows
it. `serve_until` runs a sweep every `expiry_sweep_interval` (5 s, and never
less than 10 ms): it fires every live connection whose expiry has passed. The
sweep is all in memory and touches no db. A token with no expiry is never
fired. A connection can therefore outlive its token by up to one interval
plus the close. The sweep logs the count when it closed any.

### How a connection is closed

The stop signal makes the pump send a WebSocket Close with code 1008 (policy
violation) and the reason `revoked` or `expired`. Sending it is bounded by
the 2 s close grace. Then the pump drops its pipe end, so `serve_connection`
sees EOF and runs its ordinary cleanup, as for any other end of a
connection. A client that reconnects with the same token gets the uniform 401
(revoked or expired token) from the lookup.

### The per-device cap

`max_connections_per_device` is 8. A ninth live connection of one device is
refused after the token was accepted and before the upgrade: 429, an empty
body and no `Retry-After`, because no clock ends it. It is logged as a
warning with the device id. It is neither a failure nor a success for the
limiter: the address is not forgotten. The registration is the last
step before the upgrade, so a request that holds a good token but is no
upgrade registers, is answered 400 by axum and drops its guard at once.

### The failure limiter

One `RateLimiter` per listener, shared by `/ws` and `/pair`.

- The key is the source address without the port. An IPv6 address is keyed by
  its /64 prefix, since one peer rotates freely inside its /64. An IPv4-mapped
  IPv6 address is keyed as the IPv4 address.
- Each consecutive failure locks the address out for
  `rate_base_delay * 2^(failures - 1)`, up to `rate_max_delay`.
- A request from a locked-out address is answered 429 with `Retry-After` (the
  remaining lockout in whole seconds, rounded up, at least 1) and an empty
  body. The check is the first step, before the token is read, before the
  body is parsed and before any db access. A blocked request is not itself a
  failure and does not extend the lockout, so a client's retry loop cannot
  lock itself out for good, and an attacker gets one real attempt per window.
- A success forgets the address. An address quiet for `rate_forget_after` is
  forgotten too, pruned by the next failure that needs room; no task runs for
  it.
- The map holds at most `rate_max_tracked` addresses. When a new address
  needs room, forgettable entries go first, then the entry whose lockout ends
  soonest.
- Nothing is kept on disk: a restart forgets every lockout.

What counts as a failure:

| Endpoint | Counts as a failure | Does not count |
|---|---|---|
| `/ws` | no `Authorization` header or a malformed one; an unknown, revoked or expired token (401); a revoke that won the race after the lookup (401) | the blocked request itself (429); the cap (429); an internal error (500); a wrong method (404) |
| `/pair` | a body that is not a `PairRequest` or is over 4 KiB (400); no open pairing, a wrong code or an expired pairing (403) | the blocked request itself (429); `invalid_name` (400); an internal error (500); a wrong method (404) |

A success is a registered connection on `/ws` (recorded after the
registration, so a cap refusal records nothing and a registration refused for
a revoke records only its failure) and a paired device on `/pair`.

| Limit | Value |
|---|---|
| `rate_base_delay` | 1 s |
| `rate_max_delay` | 60 s |
| `rate_forget_after` | 10 min |
| `rate_max_tracked` | 4096 |
| `max_connections_per_device` | 8 |
| `expiry_sweep_interval` | 5 s |
| `max_unauthenticated_per_address` | 8 |

These are starting values (`NetLimits::default`). Stefan confirmed them on
2026-12-17 as the values to ship, still subject to measurement: a lockout from
1 s doubling to 60 s with no free attempts, forgetting after 10 min, 8 live
connections per device, the 5 s sweep and 8 unauthenticated connections per
address. He also decided that a connect over the per-device cap is refused
(the new connection gets 429; the oldest is not closed), and that a locked-out
address is answered 429 with `Retry-After` after the TLS handshake rather than
dropped at accept. The 4 KiB `/pair` body limit is a constant in `pair.rs`.

**Per-address share of the unauthenticated slots.** Besides the total
(`max_unauthenticated`, 64), one source address may hold at most
`max_unauthenticated_per_address` (8) of them, so it cannot take them all by
trickling requests. It lives in `listener.rs`: `Slot::take` checks both limits
and takes both counts under one lock (`Unauth`), and `Slot`'s drop gives both
back; an address at 0 is removed from the map, so the map holds at most 64
entries. "One address" is the limiter's `key_of` (an IPv4 address, an IPv6
/64, an IPv4-mapped one as IPv4). The check is at TCP accept, before the TLS
handshake, where the total is checked. The total is checked first, then the address; a
connection over either is closed at once and logged at `debug` (the total's drop stays `warn`). It records
nothing in the limiter. A connection no longer counts once its token is
accepted, so authenticated connections do not use the share.

### `POST /pair`

The body is `{"code": "...", "deviceName": "..."}`; `deviceName` is optional.
The order, and every answer:

1. The method must be POST, else 404.
2. The limiter: a locked-out address gets 429.
3. The body is read, at most 4 KiB, and parsed. Else 400, an empty body, and
   a failure.
4. `Devices::redeem` runs on a blocking thread (sqlite), inside a detached
   task. It hashes the code
   before it looks at the pairing, so "no pairing" costs the same as "wrong
   code".

| Case | Status | Headers | Body | Limiter |
|---|---|---|---|---|
| wrong method | 404 | | empty | none |
| address locked out | 429 | `Retry-After` | empty | none |
| body unreadable or over 4 KiB | 400 | `Cache-Control: no-store` | empty | failure |
| no open pairing, wrong code or expired pairing | 403 | `Content-Type: application/json`, `Cache-Control: no-store` | `{"error":"pairing_refused"}` | failure |
| correct code, invalid client name | 400 | `Content-Type: application/json`, `Cache-Control: no-store` | `{"error":"invalid_name"}` | none |
| paired | 200 | `Content-Type: application/json`, `Cache-Control: no-store` | `PairResponse` | success |
| internal error, or the redeem task did not finish | 500 | `Cache-Control: no-store` | empty | none |

The refusal for no open pairing, a wrong code and an expired pairing is one
answer, so a peer cannot tell whether a pairing is open or how close it is.
The cause goes to the log only, as a warning. `invalid_name` can be told apart
because it is reached only with the correct code: it tells a peer without the
code nothing, the pairing is not spent, and the client can retry with a
better name. It applies only when the host gave no name at `openPairing`; the
host's name wins otherwise. `/pair` never frees the unauthenticated slot; the
connection ends with its one request.

The redeem, the limiter's record and the log line run in a task detached from
the connection; the handler only awaits that task to build the answer. Once the
request body has been read, a connection that drops (the peer closes) still
spends the pairing and stores the device. A drop before the body has been read
spends nothing. The success is still recorded and logged. The token is then
lost: the host has to open a new pairing and revoke the orphan device. Every
answer after the limiter check carries `Cache-Control: no-store`, the bare 400
and 500 too.

### Order of checks on `/ws`

This replaces the five steps of slice 3.

1. The method must be GET, else 404.
2. The limiter: a locked-out address gets 429, before the token is read and
   before any db access.
3. `Authorization: Bearer <token>` is read. Missing or malformed is 401, a
   failure.
4. `Devices::authenticate` runs on a blocking thread. Unknown, revoked and
   expired are 401, each a failure. An internal error is 500.
5. The token is good: the unauthenticated slot is freed.
6. The connection is registered. A revoke that won the race is 401 and a
   failure; over the cap is 429 with no `Retry-After` and records nothing.
7. The address is forgotten (the limiter's success), only now that the
   registration succeeded.
8. A request that is no upgrade gets axum's own rejection.
9. The upgrade is accepted, with the message and frame limit set.

### Logging

Never a token, a code, a hash of either, a request body or the
`Authorization` header. The handler state has no `Debug`.

| Level | What |
|---|---|
| error | an internal failure in `/ws`, `/pair` or the reply encoding, with the peer |
| warn | a 401 (peer, cause); a pairing refusal (peer, cause); an unreadable `/pair` body; the cap (peer, device id) |
| info | a device paired (peer, device id); a connection accepted, closed by device state (with `revoked` or `expired`) and ended; the sweep's count |
| debug | a rate limited request (so a flood does not fill the log); a connection dropped at accept for being over its address's share of the unauthenticated slots (peer only) |

### Known limits

- The limiter keys by address. Devices behind one shared address (a NAT, a
  subnet router or one IPv6 /64) share a lockout, so a peer on that address
  can keep the others locked out, and a pairing from that address waits with
  them. A correct code is blocked too while the address is locked.
- A registered connection on `/ws` forgets the address, so a peer that holds
  one valid token clears its own lockout, and that of everyone behind the
  same address. A request with a good token that is no upgrade registers too
  (and so clears the count) before axum rejects it; one refused by the
  per-device cap does not.
- Failures of requests that were already in flight when a lockout began still
  count, so one burst of concurrent bad requests (at most
  `max_unauthenticated`, 64) reaches the maximum lockout at once.
- One address (an IPv4 address, or an IPv6 /64) holds at most 8 of the 64
  unauthenticated slots, for the header timeout each when it trickles request
  heads or bodies; such unfinished requests are never counted as failures.
  A peer with many addresses can still fill the 64, and devices behind one
  shared address share the 8.
- The redeem task of `POST /pair` is not tied to the listener's shutdown, so
  a redeem already running when the daemon stops can finish after the
  listener has closed. The write is one sqlite insert, so the store stays
  consistent; the token is lost, as for any dropped connection.
- A device at its connection cap that keeps connecting with its valid token
  is answered 429 each time. Each attempt costs one token lookup and is not
  rate limited, since it is neither a failure nor a success. It needs a valid
  token, which is already a full login on the host (D1), so it is left
  unmetered.
- A `POST /pair` request that declares a body it never sends gets no answer.
  The header timeout (10 s) cuts the connection, and until then it holds one
  of its address's unauthenticated places. It is not counted as a failure.
- A revoked client that keeps reconnecting sees 401 and then 429.
- The cap answer and the lockout answer are both 429 and differ only in
  `Retry-After`.
- Lockouts are in memory and a restart forgets them. Past 4096 addresses the
  soonest-ending lockout is evicted, so many addresses can push one out.
- An expired connection closes up to one sweep interval after its expiry.
- `/pair` is served at once and needs a pairing to be open; without one every
  call is a failure for its address.
- The 4 KiB limit and the limiter's numbers are starting values.

### Notes for #980

- Post `{"code", "deviceName"}` to `/pair`. 200 is a `PairResponse`; 403
  `pairing_refused` is final for that code; 400 `invalid_name` can be retried
  with another name; 400 with no body is a bug in the client; 429 means wait
  for `Retry-After`.
- 401 on `/ws` means stop reconnecting: the token is unknown, revoked or
  expired. This is the D6 "revoked" card.
- 429 on `/ws` with `Retry-After` means wait; without it the device holds its
  most connections already.
- An open connection that closes with 1008 and the reason `revoked` or
  `expired` is not a network fault: do not reconnect with the same token.
- After a `devices.revoke` of the caller's own device, the reply may lose the
  race with the 1008 close. A connection closed with 1008 `revoked` after it
  sent that request means the revoke succeeded.
- A `/pair` that is cut off mid-answer may still have paired the device (see
  `POST /pair`): the token is lost, so the host opens a new pairing and
  revokes the orphan device.

### Differences from the sections above

- "Device tokens and pairing" says failed upgrades are rate limited. Every
  401 on `/ws` counts, and the one limiter is shared with `/pair`.
- "Routing and the upgrade" (slice 3) served only `/ws`. `/pair` is served too
  and other paths are still 404.
- The 429 answers and the 400 and 403 bodies of `/pair` were not named there.

### Left for later

- The client's `/pair` call and key-only pinning (#980). (done in slice 5, below)
- The revoke UI (slice 13) and the "revoked" card (slice 14).
- Remote path rules (#982).

## Slice 5 as built (#980)

`skein-client` can now connect to a remote skeind and pair with one.
`Client::connect` takes `Endpoint::Remote`: TCP, TLS pinned to one public
key, the WebSocket upgrade with the device token, then the ordinary hello.
Everything after that is the same `Client`: `request`, streams, events,
`closed`. `pair` redeems a pairing code over the same pinned TLS.
`PROTO_VERSION` is still 14. `Endpoint` is never serialized, and no
request, reply, event or frame changed.

### Where it lives

- `skein-proto` `wire/endpoint.rs`: `Endpoint::Remote(RemoteEndpoint)`, and
  `RemoteEndpoint` (re-exported from `wire`).
- `skein-client` `tls.rs`: `KeyPin` and the pinned-key rustls config.
- `skein-client` `remote.rs`: `open` (the connect sequence), `open_tls` (TCP
  and TLS, shared with `pair`) and the mapping of a failed upgrade.
- `skein-client` `ws_stream.rs`: `pump` (the WebSocket as a byte stream),
  `CloseReason`, `Timings`.
- `skein-client` `pair.rs`: `pair`, `PairError` and the answer mapping.
  `PairResponse` is re-exported from `skein-proto`.
- `skein-client` `error.rs`: the new `ConnectError` variants and
  `status_error`.
- `skein-client` `client.rs`: `Client::connect` matches `Remote`;
  `Client::close_reason`.
- `skein-daemon` `transport/net/tests/client.rs` and `client_pair.rs`: the
  loopback `wss` tests (see Tests).

### `Endpoint::Remote`

`RemoteEndpoint` has three fields:

| Field | Meaning |
|---|---|
| `addr` | `host:port` of the listener, an IP or a host name |
| `key_hash` | the pinned key: lowercase hex SHA-256 of the certificate's `SubjectPublicKeyInfo`, as in the pairing string |
| `token` | the device token |

The token is a secret. `Debug` of `RemoteEndpoint` prints it as
`<redacted>`, and `Display` of the `Endpoint` prints only
`wss://<addr>/ws`. `Endpoint::for_profile` still returns the local kind.
A bad endpoint is `InvalidEndpoint` before any socket is opened: a key hash
that is not exactly 64 lowercase hex characters, an empty address, an
address that does not make a URL, or a token that cannot be sent as a
header. The message never contains the token.

### The pin

The verifier (`tls.rs`) hashes the end-entity certificate's DER
`SubjectPublicKeyInfo` with SHA-256 and compares it with the pin. That is
the only check on the certificate. It looks at no server name, no validity
dates, no chain and no revocation data, so a renewed certificate on the
same key still connects (D2).

The handshake signatures are still verified, for TLS 1.2 and 1.3, against
the key in the presented certificate. A peer that holds the certificate but
not its private key therefore fails the handshake: the certificate is public,
the key is what the pin proves.

- The provider is ring, named explicitly (`ring_provider`), so no process
  default is needed. rustls marks it deprecated; the `expect` carries the
  reason (#881).
- TLS 1.3 and 1.2 are enabled, with no client certificate. ALPN is
  `http/1.1`.
- The SNI name is the fixed `skeind`. It only fills the field; the verifier
  ignores names.
- A key other than the pin sets a flag in the verifier and fails the
  handshake. `open_tls` reads the flag after a failed handshake and returns
  the typed `KeyMismatch`; any other handshake failure is `Tls(message)`. A
  config that cannot be built is not a handshake failure: it is
  `TlsSetup(message)` (since #1018). The caller never has to match on text.

Because the pin is checked inside the handshake, nothing is written to a
connection whose key is wrong: the token (in the upgrade) and the pairing
code (in `/pair`) have not left the machine.

### The connect sequence

`Client::connect` with `Remote`, in order:

1. Parse the pin and check the address and token (`InvalidEndpoint`), then
   build the pinned TLS config (`TlsSetup`, since #1018). Both happen before
   any network I/O.
2. TCP connect to `addr`, with `TCP_NODELAY`.
3. The pinned TLS handshake.
4. `GET /ws` with `Authorization: Bearer <token>`, the upgrade. Steps 2 to
   4 together must finish within 10 s (`CONNECT_TIMEOUT`), else `Timeout`.
5. The pump starts over a duplex pipe, and the hello runs on the other end
   as for a local socket. It has the local connect's 5 s limit, also
   `Timeout`; a version mismatch is `VersionMismatch` as before.

The WebSocket accepts a message or frame of at most 4 MiB
(`MAX_WS_MESSAGE`). The server sends at most 64 KiB per message, so the
limit only bounds what a misbehaving peer can make the client buffer. It
matches the server's own incoming limit.

### Outcomes of `/ws`

| Outcome | `ConnectError` | What the caller does |
|---|---|---|
| nothing connects (refused, unreachable, timed out at the OS) | `Io` | the host is offline; retry later with backoff |
| the key is not the pinned one | `KeyMismatch` | stop, never retry on its own; the user must pair again |
| the app's own TLS setup fails, before any network I/O (since #1018) | `TlsSetup` | stop: retrying cannot help |
| the handshake fails for any reason but the pin | `Tls` | report it; a retry may help |
| 401 | `Unauthorized` | stop: the token is unknown, revoked or expired; this is the "revoked" card |
| 429 with `Retry-After: <seconds>` | `RateLimited { retry_after }` | wait that long |
| 429 without a usable `Retry-After` | `DeviceLimit` | the device holds its most connections already; do not hammer |
| any other status (404, 403, 500, a 400 for a non-upgrade) | `Http(status)` | not a skeind listener, or a fault; report it |
| the upgrade is answered with something that is not HTTP, or breaks the protocol | `Protocol` | report it |
| TCP, TLS and upgrade take over 10 s, or the hello over 5 s | `Timeout` | treat as offline |
| the host closes the WebSocket with 1008 `revoked` or `expired` after the upgrade but before the hello reply | `Closed(reason)` | stop: do not reconnect with the same token (the "revoked" card) |
| the hello names another protocol version | `VersionMismatch` | update the host (D4) |

A `Retry-After` that is not a plain non-negative integer reads as absent. On
a remote endpoint a TCP failure is always `Io`, never `NotRunning`.
`NotRunning` means "nothing listens on the local socket, start the daemon"
(the supervisor acts on it, #800), and that is wrong advice for a remote
host: the app must never try to launch skeind for it. `Io` carries the
cause.

### The byte stream

`pump` is the client's mirror of the daemon's `ws_stream.rs`. The `Client`
runs on one end of a `tokio::io::duplex` pipe of 64 KiB, and the pump moves
bytes between the other end and the WebSocket. Outgoing, it reads the pipe in
pieces of at most 64 KiB (`write_chunk`) and sends each as one Binary
message. Incoming, a Binary message is written to the pipe whatever its
boundaries. The pipe is bounded, so backpressure holds both ways.

Keepalive uses the server's numbers:

| Setting | Value |
|---|---|
| `ping_interval` | 20 s: the client sends a Ping |
| `silence_timeout` | 60 s: nothing at all received ends the pump |
| `write_timeout` | 60 s: the longest one send, ping or flush may take |
| `close_grace` | 2 s: the closing handshake |

Any message received (data, Ping, Pong) restarts the silence clock. A
received Ping is answered with a Pong: tungstenite queues the Pong when it
reads the Ping, and the pump flushes at once, so an idle client still
answers a server ping. Known limit, as on the server: the clock restarts per
whole message.

The pump ends, in every case, by dropping its pipe end, so the client's
reader sees EOF and fails the connection exactly as for a local socket:

- The server's Close (answered), or the stream ends.
- A Text message: the pump closes with 1003 `binary only`.
- Silence for 60 s, a send that fails or takes over 60 s, or a WebSocket
  error. The pump drops the socket without a closing handshake.
- The client dropped its pipe end.

A dropped `Client` stops its tasks and drops the pipe end; the pump then
sends a Close (bounded to 2 s) and ends, so the server's connection ends and
its slot in the per-device cap is freed.

### The close reason

`Client::close_reason()` is `Some` only when the server closed the
connection with code 1008 and exactly the reason `revoked` or `expired`
(`CloseReason::Revoked`, `CloseReason::Expired`). It is `None` on a local
connection, on a network drop, and on any other close. The pump records the
reason before it drops its pipe end, so it is already set when `closed()`
resolves: a caller that waits on `closed()` and then reads the reason never
sees `None` for a close that carried one.

A reason means the token is dead: do not reconnect with it. It is also how a
caller reads its own revoke. After a client sends `devices.revoke` for its
own device, the reply can lose the race with the 1008 close. A connection
closed with `Revoked` after that request was sent means the revoke
succeeded (see "Notes for #980", above).

### `pair`

```
pub async fn pair(addr: &str, key_hash: &str, code: &str,
                  device_name: Option<&str>) -> Result<PairResponse, PairError>
```

`addr` and `key_hash` come from the user's input and
`parse_pairing_string`. The call opens TCP and the pinned TLS, so a wrong key
fails the handshake before the code is sent (`KeyMismatch`, and the pairing
on the host stays open). It then sends one `POST /pair`
(`Content-Type: application/json`, `Connection: close`) with the body
`PairRequest`; the device name key is absent when there is no name. The
answer body is read up to 16 KiB (`MAX_RESPONSE_BODY`), and the whole call
has 15 s (`PAIR_TIMEOUT`). One call is one attempt: a failed attempt locks
the caller's address out on the server (1 s, doubling to 60 s), so the
client never retries.

| Answer | `PairError` | What the caller does |
|---|---|---|
| 200 with a `PairResponse` | `Ok` | store the token under the `daemonId` |
| 403 `pairing_refused` | `Refused` | final for this code; the user opens a new pairing |
| 400 `invalid_name` | `InvalidName` | the code is not spent; ask for another name and call again |
| any other 400 | `BadRequest` | a client bug |
| 429 | `RateLimited { retry_after }` | wait; `retry_after` is `None` when the header is missing or not an integer |
| 500, or any other status (also a 403 with another body) | `Server(status)` | report it |
| the key is not the pinned one | `KeyMismatch` | the code was not sent; the user must check the pairing string |
| other TLS failure | `Tls` | nothing was sent |
| TCP failure | `Io` | the host is unreachable; nothing was sent |
| bad key hash or address | `InvalidEndpoint` | nothing was sent |
| the timeout fired before the request was handed over | `Timeout` | nothing was paired |
| the request was, or may have been, sent, and the connection failed or timed out before a complete answer | `Interrupted` | the device may be paired |
| a 200 whose body is not a `PairResponse`, or a body over 16 KiB | `Protocol` | a 200 here also means the device may be paired |

`Interrupted` is the boundary to know. From the moment the request is handed
to the connection, a failure may have followed a request the server read. It
is set before the send, so the narrow case where the connection died before
any request byte left is also `Interrupted`; that errs in the safe direction
(the caller is told the device may have been paired).
The server spends the code once it has the body and finishes the redeem even
if the peer goes away (see `POST /pair` in slice 4), so the device can exist
on the host while its token is lost. The host then opens a new pairing and
revokes the orphan device. An unusable 200 is the same case. Everything
before that point (`InvalidEndpoint`, `Io`, `KeyMismatch`, `Tls`, `Timeout`)
paired nothing.

### Secrets

Never logged, printed or put in an error or in `Debug` output: the device
token, the pairing code, any request or response body of `/pair`, and the
`Authorization` header. `RemoteEndpoint`'s `Debug` redacts the token. A
`Protocol` error never quotes a body, because a serde message can quote its
input, and the 200 body holds the token. The only log lines are at `debug`
and carry a TLS error text, not an input.

### Tests

The loopback `wss` tests live in `skein-daemon`, under `transport/net/tests/`
(`client.rs` for connect, `client_pair.rs` for `pair`), next to the listener
tests and on the real `Net` rig. `skein-daemon` already dev-depends on
`skein-client`, and `skein-client` must not depend on `skein-daemon`, so the
test that needs both sits on the daemon side. They cover: a paired token with
the right key connects and the handler sees the device; a wrong key is
refused and the server never sees the token; unknown, revoked and expired
tokens are `Unauthorized`; a failed attempt is followed by `RateLimited`
with its `Retry-After`; the per-device cap is `DeviceLimit` and frees a slot
on drop; revoke and expiry close a live client with `Revoked` and `Expired`;
an idle client answers pings and outlives the silence timeout; requests and
responses of several MiB round trip; a dropped client ends the server's
connection; `pair` with the right code, a wrong code, a bad name then a good
one, a wrong key that leaves the pairing open, and the lockout after a
refusal.

`skein-client`'s own tests need no daemon:

- `tls/tests.rs`: the pin accepts its key, refuses another and flags it,
  pins the key and not the certificate, refuses a server without the private
  key, parses only 64 lowercase hex characters. The pin and the
  private-key cases run on a TLS 1.3 server and again on one restricted to
  TLS 1.2 (`tls12_*`), so `verify_tls12_signature` is exercised too.
- `ws_stream/tests.rs`: the pump on a scripted WebSocket server, with short
  timings: chunking, reassembly at any boundary, ping and pong, silence,
  Text, every close reason, dropping the pipe.
- `pair/tests.rs` (the answer mapping, and that no error carries the code or
  the token) and `pair/tests/loopback.rs` (`pair` against a scripted HTTPS
  server: the request shape, every status, interruption, the body cap, a
  silent server).
- `tests/remote.rs`: `close_reason` is readable once `closed()` resolves, a
  network drop has none, a close 1008 before the hello reply is
  `ConnectError::Closed`, a dropped `Client` closes the WebSocket, and a bad
  endpoint is `InvalidEndpoint` without the token.

### Dependencies

`skein-client` gains `rustls` (ring, std, tls12), `tokio-rustls` (ring,
tls12), `rustls-webpki` (std), `rustls-pki-types`, `ring`,
`tokio-tungstenite` (the `handshake` feature only: the TLS is the client's
own, so tungstenite brings none), `futures-util` (sink), `hyper` (client,
http1), `hyper-util` (tokio) and `http-body-util`. The dev-dependency is
`rcgen` (ring, pem). The versions and features match `skein-daemon`'s. No
new package entered either lockfile: each was already locked through the
daemon, so `Cargo.lock` and `app/src-tauri/Cargo.lock` only gain dependency
edges on `skein-client`. The dependency rule holds: `skein-client` does not
depend on `skein-daemon`.

### Differences from the sections above

- "Transport" says both sides ping every 20 s and drop a peer silent for
  60 s. As built the client does exactly that; it uses its own pump, not the
  daemon's, because the two crates must not depend on each other. The two
  pumps duplicate a small amount of code and must be kept in step.
- "Transport" says the client side adds `tokio-tungstenite` with rustls.
  As built the TLS is the client's own (so a failed key can be told apart),
  and tungstenite only does the WebSocket on the TLS stream.
- "Device tokens and pairing" step 10 says the client can confirm it reached
  the daemon it paired with. `Client::daemon_id()` returns it; `connect`
  does not compare it with anything, because the endpoint carries no daemon
  id. The caller compares it.
- The outcomes of a refused upgrade, the 10 s and 15 s limits and the 16 KiB
  answer cap were not named there.

### Known limits

- While the client's own reader is not consuming and the 64 KiB pipe is full,
  the pump is blocked writing to it: it answers no pings and checks no silence
  clock, so the host drops the connection after its silence timeout. The
  host's pump has the same coupling.
- Already stated above and not repeated: `Client::connect` does not check
  which daemon answered (the caller compares `Client::daemon_id()`), a
  `Retry-After` on a `/ws` 429 that is not a plain integer reads as
  `DeviceLimit`, and `KeyPin` accepts lowercase hex only, as the pairing
  string does.

### Left for later

- Storing the token and the host list (slice 12; done in #987, see "Slice
  12 as built (#987)").
- The reconnect policy, backoff, and acting on these errors in the app
  (slice 10; the remote side is in #987). Nothing in `skein-client`
  reconnects: a closed `Client` stays closed.
- The "revoked" card (slice 14).
- `DaemonSet::add_remote` had no caller here; it has one since #987.

## Slice 7 as built (#982)

A request from a remote origin is now checked against the path scope before
any handler runs. A local origin is unchanged. `PROTO_VERSION` is still 14:
no request, reply or frame changed shape; a refused request gets a bare code
in the ordinary error reply.

### Where it lives

- `skein-daemon` `dispatch/remote_scope/`:
  - `mod.rs`: `RemoteScope` (the workspace root and the stored room folders),
    its three checks (`check_scoped`, `check_review`, `check_root`) and
    `resolve`, the canonical form of a path that may not exist yet.
  - `claims.rs`: `claims`, the table from a request to the paths and ids it
    carries and the rule each falls under, and `check_id`. Pure, no disk.
  - `gate.rs`: `gate`, which reads the claims, checks the ids, loads the scope
    and checks the paths.
  - Tests: `tests.rs` (the scope itself, links, filesystem-root rooms),
    `gate_tests.rs` (the wiring in `dispatch_with`), `family_tests.rs` (one
    refusal per path-carrying request), `win_tests.rs` (Windows path shapes on
    disk), `rooms_tests.rs` (room commands,
    worktrees, stored rooms, the local origin), `review_path_tests.rs` (the
    review path rule, `request_now`) and `id_tests.rs` (`invalid_id`).
- `skein-daemon` `win_path.rs` and `win_path/links.rs`: the Windows string
  and link screens.
- `skein-daemon` `workspaces/scope.rs`: `canonical_absolute` and `io_code`,
  the canonicalize step and its io-to-code mapping. `workspaces/browse.rs`
  and `remote_scope` both call it, so the folder browser and the gate
  resolve a path the same way.
- `skein-daemon` `dispatch/mod.rs`: the one call in `dispatch_with`.

### The gate

`dispatch_with` calls `remote_scope::gate` once, for
`ConnectionOrigin::Remote` only and before the `match` that hands the request
to its group. A `Local` origin never enters the module. Each refusal logs one
`info` line with the device id, the request name and the code.

The claims are read from the request without touching the disk. The ids
among them (`Claim::Id`) are checked on the spot with `check_id`. A request
with no path claims returns at once and costs nothing more. One with path
claims loads the stored room folders (`room_cwds`, sqlite), builds a
`RemoteScope` from them and the workspace root, and resolves the claims
(disk IO), in order. The first refusal wins. A database error refuses (the
error string is the code); there is no scope without the room list.

Where that runs depends on `Dispatcher::yields`. A request that can yield
does it on the blocking pool. One that cannot yield (git `watchStart`,
`headWatchStart` and `proposeWorktreePath`, review `discoveryStart`, resume
`claudeTranscriptStat`, ...) may arrive as a `RequestNow` frame: the network
transport routes it to `request_now_with` with the `Remote` context and
`InProcessLink` polls it once. The blocking pool is refused inside that poll,
so these are checked inline, with no await. Their handlers already do their
own disk work inline.

```mermaid
flowchart TD
    A[request in] --> B{origin Local?}
    B -- yes --> H[handler]
    B -- no, Remote --> C{claims}
    C -- refused outright --> R1[local_only / not_absolute]
    C -- none --> H
    C -- some --> I{ids valid?}
    I -- no --> R3[invalid_id]
    I -- yes --> D["resolve paths: blocking pool, or inline if the request cannot yield"]
    D --> E{in scope?}
    E -- yes --> H
    E -- no --> R2[refusal code]
```

Figure: the gate in `dispatch_with`. Renders this section and
`dispatch/remote_scope/`; the text is authoritative.

1. A local request goes straight to its handler.
2. A remote request has its claims read. `daemon.stop` is refused
   `local_only` here, and a room patch whose `cwd` is not a string or null is
   refused `not_absolute`.
3. No claims: the handler runs.
4. Ids that would become file names are checked first (`invalid_id`).
5. Path claims are resolved against the root and the stored rooms: on the
   blocking pool for a request that can yield, inline for one that cannot.
   All in scope: the handler runs. Otherwise the first refusal code is
   returned.

### Resolution

- A path must be absolute, else `not_absolute`. A stored room folder that is
  not absolute is skipped; it is never resolved against the daemon's own cwd.
- An existing path is canonicalized by the OS (`dunce::canonicalize`), so
  symlinks, Windows junctions and `..` are resolved before the comparison.
- A path that does not exist is resolved through its deepest existing
  ancestor: that ancestor is canonicalized and the rest must be plain names
  appended to it. A `..` anywhere in a path that does not exist is refused
  `not_found`, because it cannot be told from an escape once a link sits in
  the middle. A tail with any component other than a plain name is refused
  `not_found` too.
- On Windows only, a not-yet-existing tail segment ending in `.` or a space
  is refused `not_found`: Win32 trims it, so the name compared is not the
  name used.
- A dangling link is refused, never read as a plain name: `symlink_metadata`
  finds it, and the canonicalize then fails with the io code.
- "Under" is component-wise (`workspaces::scope::is_under`), so `/srv/work/ab`
  is not under `/srv/work/a`.
- Windows screens the path string and its links before any of this: "Files and
  path scope", "On Windows".
- The stored room folders are resolved the same way, so a folder that is gone
  (an archived room whose worktree was removed) still counts as scope. A room
  folder that resolves to a filesystem root (`/`, `C:\`, a UNC share root:
  no final component) is skipped, because it would make the whole disk
  reachable. The home directory is not skipped, and neither is the workspace
  root itself.
- A review file path is not joined to its folder. The gate asks the review
  handlers' own functions: `relative_key(cwd, path)` (turns `\` into `/`,
  refuses a path outside the worktree and any `.` or `..` segment), then
  `abs_path(cwd, key)`, and checks that file under rule 1. A path with no key
  is `not_relative`; the handlers' `norm(path)` fallback is never reached.
  `accept` and `reject` hand `path` itself to `abs_path`, so for them the key
  must also equal `path`.
- The gap between resolving and using the path is accepted, as in
  `workspaces::browse`: exploiting it needs write access inside the scope.

### The claims table

Rule 1 means "under a stored room's folder or the workspace root". Rule 2
means "under the workspace root", and room folders do not count. `claims` is
exhaustive: every request group is an arm and every group that carries a path
names each of its variants, so a new request or room command does not compile
until someone has decided what it claims.

| Request | Rule |
|---|---|
| `git` `isRepo`, `inspectFolder`, `repoIdentity`, `headBranch`, `status`, `diff`, `watchStart`, `headWatchStart` | 1 on `path` |
| `git` `proposeWorktreePath` | 1 on `repo_path` |
| `git` `addWorktree` | 2 on `repo_path` and `worktree_path` |
| `git` `restoreWorktree` | 1 on `repo_path` and `worktree_path` (the folder is stored, reopen needs it) |
| `git` `watchStop` | none (a watcher id) |
| `fs` `listDir`, `readFileText`, `readImageBytes`, `writeFileText` | 1 on `path` |
| `spawnEnv` `listHarnessAgents` | 1 on `cwd` |
| `spawnEnv`, the rest (settings, previews, CLI versions, defaults) | none (the daemon's own host, D1; no client path) |
| `resume` `opencodeListSessions`, `hermesClaimSession`, `claudeTranscriptStat` | 1 on `cwd` |
| `resume` `claudeTranscriptStat`, `claudeSessionExists`, `opencodeSessionExists`, `hermesSessionExists`, `hermesClaimSession` | `invalid_id` check on the session id (`claimed` ids for the claim) and the Hermes `profile` |
| `harnessEvents` `claudeAttach`, `opencodeAttach` | 1 on `cwd`; id check on `sessionId` (opencode: when present) |
| `harnessEvents` detach and reattach | none (ids of attached adapters) |
| `review` `pending`, `discoveryStart` | 1 on `cwd` |
| `review` `accept` | 1 on `cwd`, and on the review file `path` when given, which must be its own key |
| `review` `reject` | 1 on `cwd`, and on the review file `path`, which must be its own key |
| `reviewSurface` `scope`, `setBase`, `signoffStatus`, `setSignoff` | 1 on `cwd` |
| `reviewSurface` `file`, `imageBytes` | 1 on `cwd`, and on the review file `path` |
| `reviewSurface` `addThread` | 1 on `cwd`, and on the review file `filePath` of the thread when it is a non-empty string (an element thread has one too; an empty one is stored as it is, no claim) |
| `reviewSurface`, the rest (`markViewed`, `elementSeen`, `elementThreads`, thread and comment edits, `resolveThread`) | none (the path is only a stored key, never joined or read; the others address stored rows by id, and an element's root comes from the stored room) |
| `rooms.execute` `CreateRoom` | 2 on `cwd`, `repoRoot` and every harness `cwd` in the record, when present; id check on each harness's `sessionId`, `hermesProfile` and shell claim `sessionId` |
| `rooms.execute` `RepointRoom` | 2 on `cwd` and on `repoRoot` when present |
| `rooms.execute` `AddHarness` | 1 on the harness `cwd` when present; the same id checks as `CreateRoom` |
| `rooms.execute` `PatchRoom` | 2 on `fields.cwd`; absent or null is no claim |
| `rooms.execute` `PatchHarness` | 1 on `fields.cwd`; absent or null is no claim; id check on `fields.hermesProfile` when a string (`sessionId` is refused by the handler) |
| `rooms.execute` `SetShellClaim` | id check on `sessionId` |
| `rooms.execute`, the other commands | none (rooms and harnesses by id, no folder) |
| `rooms` `load`, `flush`, `list`, `recheckGate`, `confirmSameRepo` | none (stored rooms, no client path) |
| `daemon.stop` | refused `local_only` |
| `daemon` `status`, `perfSpans` | none |
| `workspaces` | none (the group checks its own root, #981) |
| `devices` | none (the group checks its own origin, #977) |
| `harnessArgv` | none (string work on the records given; no disk) |
| `hermesProfile` `entryPreview`, `inject` | id check on `profile` (a directory under the daemon's own home) |
| `hermesActions` `attach` | id check on `sessionId` and `hermesProfile` |
| `phase`, `delivery`, `pty`, `harnessLog`, `todos`, `agentApi`, `design`, `planUsage`, `structured`, `telemetry` | none (ids, flags, text and option values) |
| `runner` `sessionReport` | id check on `report.sessionId` when a string (capture, replace) |
| `runner`, the rest | none (ids; the spawn uses the stored record's folder, which the room commands above scoped when it was written; `envProfile` names a settings profile, never a path) |

`check_id` refuses an id that is empty, is `.` or `..`, or contains `/`, `\`,
`:` or a NUL: one plain file name. A Claude session id is joined into
`<home>/.claude/projects/<dir>/<sid>.jsonl` unsanitised by the harness
crate, so without the check `claudeAttach` would tail any `*.jsonl` and
`claudeSessionExists` would be a file-exists oracle. Ids that only key a
database row (harness, room and PTY ids, the `pending` harness ids of
`hermesClaimSession`) carry no claim. The opencode and `claimed` ids are
checked although they only match rows: it is cheap. `elementSeen`'s and an
element thread's source file reach the disk only through the handler's own
`resolve_under`, and only to read a line whose digest the daemon served.

Rule 3 for `devices.openPairing` is the slice 2 refusal, not repeated here.

### Refusal codes

All are bare codes in the ordinary error reply. The first claim that fails
decides.

| Code | When |
|---|---|
| `local_only` | `daemon.stop` from a remote origin. |
| `not_absolute` | A claimed path is not absolute (on Windows also rooted or drive-relative); also a room patch whose `cwd` is neither a string nor null. |
| `not_relative` | A review path (the review and reviewSurface `path`, a thread's `filePath`) that `relative_key` does not accept (outside the worktree, a `..` segment), or, for `accept` and `reject`, that is not its own key (a `\`, an absolute path). |
| `invalid_id` | An id that would become a file name is `.`, `..`, or contains `/`, `\`, `:` or a NUL. An empty id is left to the handler. |
| `no_workspace_root` | Rule 2 with no workspace root configured; rule 1 with no root when the path is under no room. |
| `outside_workspace_root` | Rule 2, the path resolves outside the root. |
| `outside_remote_scope` | Rule 1 with a root configured, the path is under no room and not under the root. On Windows also a path or link target the screens refuse, under either rule. |
| `not_found` | The path or its ancestors cannot be found, a dangling link, a `..` in a path that does not exist, or a non-name component in the tail. |
| `not_a_directory`, `permission_denied`, `unreadable` | The io failure while resolving (`workspaces::scope::io_code`), and any database error from the room list as its own message. |

### Differences from the sections above

- Rule 1's list does not name git `isRepo` and `headBranch`; both are
  checked, since they read a client path.
- Rule 2 names `CreateRoom` and `RepointRoom`. The harness `cwd`s inside the
  `CreateRoom` record are checked under rule 2 too, and `AddHarness`'s harness
  `cwd` and `PatchRoom`'s and `PatchHarness`'s `cwd` are checked, because a
  patch or a new harness could otherwise set a folder those commands refuse.
  `AddWorktree`'s two paths are rule 2, as the design says; `restoreWorktree`
  is rule 1.
- The test list says "a nonexistent path". It is not refused outright: it
  resolves through its deepest existing ancestor, because a new worktree
  folder and a new file do not exist yet. It is refused only for a `..` in
  it, a dangling link, or when no ancestor exists.
- The review and reviewSurface `path` fields are relative to `cwd`. They are
  not joined to it: the gate asks the handlers' own `relative_key` and
  `abs_path` (see Resolution), so it names the file the handler will use. One
  with no key is refused `not_relative`, also a `../` path to an existing file.
- The design says every stored room's folder is in scope. A room folder that
  is a filesystem root is not: it would widen the scope to the whole disk.
- A stored room folder that is gone still counts as scope, and a stored
  folder that is not absolute is ignored.
- fs requests still pass `ensure_room_scope` in their handlers (room folders
  only, no workspace root), so for fs a remote origin gets the narrower of
  the two checks.
- Rule 3's `daemon.stop` refusal is `local_only`, the code `devices.openPairing`
  uses.

### Left for later

- Nothing in the claims table is checked against what a handler does with the
  path later: the gap between resolve and use stays (above).
- Spawn settings are unrestricted by D1. Through them a remote client can
  point the Hermes root elsewhere and then call `hermesProfile.inject`, which
  writes outside the scope.
- `harnessEvents.opencodeAttach` `port` makes the daemon connect to a
  localhost port the client chooses.
- The same unsanitised session id exists for a local origin, in
  `skein-harness`; #1008 covers it.

## Slice 12 as built (#987)

The app now keeps a list of remote hosts, pairs with one from Settings,
keeps its device token in the OS keychain and connects it. Each enabled
host gets a `Supervisor` in the `DaemonSet` (`add_remote` has its first
caller), so slice 10's per-daemon link, state, subscription and reconnect
apply to it. `PROTO_VERSION` is still 14: nothing changed on the wire, in
`skein-client` or in `skeind`. This slice is the app's side only.

### Where it lives

- `app/src-tauri/src/hosts/model.rs`: `HostEntry`, `HostList`, address and
  port validation.
- `hosts/store.rs`: `hosts.json` (`load`, `save`, `StoreError`).
- `hosts/keychain.rs`: the `TokenStore` trait, `OsKeychain` (the `keyring`
  crate) and `KeychainError`.
- `hosts/pair_error.rs`: `HostError`, `HostErrorCode` and the exhaustive
  mapping from `PairError`.
- `hosts/service.rs`: `HostService`: pair, enable and disable, remove,
  retry, list, and the start-up connect. It takes its three outside
  things as traits (`Pairer`, `Connections`, `TokenStore`) so its tests
  need no Tauri, network or keychain.
- `hosts/app.rs`: the real `Pairer` (`skein_client::pair`), `Connections`
  (over the managed `DaemonSet`) and `init`, called from `setup.rs` right
  after `connect::daemon`.
- `commands/hosts.rs`: the five Tauri commands, and nothing else.
- `daemon_conn/remote.rs`: what differs for a remote supervisor: the
  failure table (`classify_remote`), the backoff wait, `Config::remote`,
  `connect_remote` and `shut_down`.
- `daemon_conn/state.rs`: `DaemonState::Refused` and `RefusedReason`.
  `launcher.rs`: `remote_seams`. `set.rs`: `add_remote` and
  `remove_remote`.
- `app/src/hosts/`: the Settings, Hosts section, the host store hook, and
  the host selector above the daemon-backed Settings panels.

### The host list

`hosts.json` sits in the app's data directory (`app_data_dir()`). It holds
`{"hosts": [...]}`, in insertion order, and each entry has seven fields
and no more:

| Field | Meaning |
|---|---|
| `daemonId` | the host's persistent id; the key of the entry and of its keychain item |
| `name` | the host's name from the pair answer, else the address |
| `address` | host name or IP, no port; an IPv6 literal is stored without brackets |
| `port` | 1 to 65535 |
| `keyHash` | the pinned key, lowercase hex SHA-256, from the pairing string |
| `deviceId` | this device's id on the host, from the pair answer |
| `enabled` | whether the app connects it |

There is no token field, so no code path can write one. Writes go to
`hosts.json.tmp` and are renamed over the file.

A missing file is an empty list. A file that cannot be read, or is not a
valid list, is an error that the service keeps instead of a list: nothing
is connected, every command returns `store_failed` with a message that
names the file and never quotes it, and the file is never overwritten. The
user fixes or removes it. Pairing checks this first, so a code is not
spent against a file that cannot be saved.

An address is trimmed and refused when it is empty, has spaces, has a
scheme (`://`), has `/ ? # @`, has a port in it, has characters a host name
cannot have, or is a bad IPv6 literal. A bracketed IPv6 literal is
accepted and stored bare. The port is its own field.

### The keychain

`OsKeychain` uses the `keyring` crate. The service name is the bundle
identifier, so the dev, local and release profiles keep apart. The account
is the daemon id. The item holds the device token and nothing else.

On Windows the item is written with local-machine persistence (the probe
item too), not the library default, Enterprise, which can roam with a domain
profile. The target name does not include the persistence, so items written
earlier still resolve.

`keyring` errors `NoStorageAccess`, `PlatformFailure` and `NoDefaultStore`
become `KeychainError::Unavailable`, which reaches the user as
`no_keychain`: no OS keychain or secret service is available, or it is
locked. Every other error is `Failed`, `keychain_failed`. There is no
fallback: the token is never stored in a file, and the message says so.

`probe` writes a throwaway item (`skein-probe-<pid>-<nanos>`), reads it
back, and deletes it. Pairing calls it before it sends the code. A pairing
code is single-use, so a keychain that cannot store the token must fail
before the code is spent, not after.

### Pairing, in order

`hosts_pair` takes `address`, `port`, `pairingString` and `deviceName`. In
`HostService::pair`:

1. Validate the address and the port (`invalid_address`, `invalid_port`).
2. Parse the pairing string with `parse_pairing_string`
   (`invalid_pairing_string`).
3. Take the service's command lock, then read the host list
   (`store_failed` when the file is corrupt).
4. Probe the keychain (`no_keychain`, `keychain_failed`).
5. Call `skein_client::pair` with `host:port` (an IPv6 literal bracketed),
   the key hash and the code, and the trimmed device name (absent when
   empty). The pinned TLS and the single attempt are slice 5's. A
   `PairError` becomes a `HostError` (see the table below).
6. If the answered `daemonId` is the local daemon's own id, refuse with
   `is_local`: nothing is stored. The device does exist on the host by
   then, as for any later failure, and the message names its id and says to
   remove it with `skeind devices revoke <id>`.
7. Remember any token already stored for that id, then store the new one.
   A keychain failure here says the same (device id, `skeind devices
   revoke`), and never the token.
8. Read the list again (it is not the copy from before the network call),
   write the entry (`enabled: true`) into the list, replacing an entry of
   the same id in place, else appending, and save `hosts.json`. If the save
   fails, put the previous token back (or delete the new one), and return
   `store_failed` with the advice to remove the device on the host with
   `skeind devices revoke`.
9. Connect: build a `RemoteEndpoint` (`host:port`, the pinned hash, the
   token from the pair answer), a `Config::remote`, a `Supervisor`,
   `add_remote`, then `connect_remote`. An old supervisor of the same id is
   shut down first, so a re-pair replaces the connection.
10. Emit `skein://hosts-changed` and return the `HostView`, whose `state` is
    the first attempt's result. A pair that succeeded is returned even when
    that state is `failed` or `refused`; the host's state says why.

Pair, enable and disable, remove, a retry that has to start a host, and the
start-up connect each hold one async lock for their whole run, so two of
them never interleave: a remove during a pair waits for it, two pairs both
end up listed, and a disable cannot land between a pair's save and its
connect. Reading the list takes no lock. The keychain and `hosts.json`
are blocking, so they run on the blocking pool, and every command is async:
an OS keychain prompt cannot freeze the window. `hosts_list` reads memory
only.

The name stored is the host's `hostName` from the answer, else the
address. The webview's form requires a device name; the command itself
accepts an empty one and sends none.

### Connecting and the states

A host never has a launcher: `remote_seams` gives its supervisor seams
whose start and end of a daemon refuse, and whose tray start does nothing.
It shares the local seams for events and state emission. It is not served
the app's daemon-to-client calls (`design.*`, `files.dirty`, capture): the
hello to a remote daemon advertises no capabilities, so skeind routes none
to it, and `adopt` answers any call that arrives anyway with an error at
once, never reaching the webview or the screenshot seam. The design tunnel
(#992) did not change that: it is app-to-daemon requests only. See "Client calls
from a remote daemon" in "Slice 17 as built (#992)".

A remote that answers with the local daemon's own id (an address that
reaches this computer's skeind) is refused `wrongDaemon`, with a message
saying so. `adopt` checks it against the local daemon's id on every connect;
when the local id becomes known after the remote connected, the local
adopt tells the set, and the remote is shut to the same refused state (no
`connected` is stored after that). `AppConnections` finds a remote with
`DaemonSet::remote`, never through `resolve`, which answers with the local
supervisor for that id.

`DaemonState` gains `refused { reason, message }`: the host will not be
used until the user acts, and the app never retries it. The reasons
(camelCase on the wire):

| `reason` | Cause | Retried by the app |
|---|---|---|
| `unauthorized` | `/ws` answered 401: the token is unknown, revoked or expired | no |
| `revoked` | the host closed the connection with 1008 `revoked` | no |
| `expired` | the host closed the connection with 1008 `expired` | no |
| `keyMismatch` | the host's key is not the pinned one | no |
| `deviceLimit` | the device holds its most connections already (429 with no usable `Retry-After`) | no |
| `wrongDaemon` | the hello answered with another `daemonId` than the entry's | no |
| `noToken` | the keychain holds no token for an enabled host | no |
| `badEndpoint` | the stored address, key hash or token cannot make an endpoint (`ConnectError::InvalidEndpoint`, since #989) | no |
| `tlsSetup` | the app could not set up its own TLS client (`ConnectError::TlsSetup`, since #1018); not `badEndpoint`, because pairing again would not help | no |

`revoked` and `expired` are read from `Client::close_reason()`: at connect
(`ConnectError::Closed`) and when a live connection closes. A live
connection closed with a reason goes to `refused` and is not reconnected.
The refusal message names no token or code.

How `classify_remote` reads every other `ConnectError`:

| Error | State | Next |
|---|---|---|
| `VersionMismatch` | `mismatch`, kind `protocol`, with both protocol versions | none until the user retries |
| `RateLimited { retry_after }` | `failed`, with the error text | retry, waiting at least `retry_after` |
| `InvalidEndpoint` | `refused`, reason `badEndpoint` (since #989; the client's detail is left out of the message) | none until the user removes the host and pairs again |
| `TlsSetup` | `refused`, reason `tlsSetup` (since #1018; one attempt, the detail goes to the log) | none until the user retries |
| `NotRunning`, `Io`, `Timeout`, `Tls` (handshake only), `Http`, `Protocol`, `NotOwner` | `failed` | retry by the backoff |

The match has no wildcard, so a new `ConnectError` must be placed. A remote
`NotRunning` never starts a daemon.

`failed` is the "offline" of the design. It is the only state the app
retries by itself, with the remote backoff 1, 2, 5, 10 and 30 seconds, the
last repeating. A `Retry-After` from the host is a floor: the wait is the
larger of the table's entry and the floor. The retries start after the
first attempt fails, on a task of their own, and stop when the host
connects, is refused, mismatches, is removed, or an explicit connect
takes over (the epoch moves). A connection that was up and drops goes
`reconnecting` and the same loop runs, with its first attempt at once. A
close the host announced on purpose (a reason) is `refused`, not
`reconnecting`.

Since #1028 a remote daemon's announced stop (a service restart, `skeind
update`, a stop on purpose) is read as a lost link. The app stays
`connected` until the connection closes, then goes `reconnecting` with its
first attempt at once, then `failed` between attempts. There is no time
limit: the loop runs until the host connects, is refused, mismatches, is
disabled or removed. The announcement does not say whether the daemon comes
back, and a crashed host was already retried forever. A close reason
(`revoked`, `expired`) still wins and is never retried. So a remote goes
`stopped` only when its supervisor is shut down (see below). The local
daemon is unchanged: an announced stop is `stopped` and is not retried.

Since #1029 the app's connection log lines carry the daemon id and whether
it is the local daemon, and a successful reconnect logs one line with the
id and the number of attempts.

The local daemon's states, backoff (1, 2, 5) and close handling are
unchanged: a close reason is ignored for it, and `refused` cannot occur
for it (the banner shows it like `failed` if it ever did).

A user retry (`hosts_retry`) does nothing for a disabled host. For an
enabled one with a supervisor it calls `Supervisor::start`, which makes a
new attempt from `stopped`, `failed`, `mismatch` or `refused` and changes
nothing in `connecting`, `connected` or `reconnecting`; when that attempt
fails as offline the backoff loop starts again. A host with no supervisor
(it had no token, or the keychain was unreadable) reads the token again
and takes the enable path, so a token added since is picked up.

**Enable, disable, remove.**

- Enable reads the token first (a keychain error changes nothing, and
  nothing is written), saves `enabled: true`, then connects. No token:
  the host lists with state `refused`, reason `noToken`, and has no
  supervisor.
- Disable saves `enabled: false`, shuts the supervisor down and keeps the
  token. The host view has `state: null`. The shutdown emits a last
  `daemon-state` event, `stopped` with "This host was removed.", which is
  the text of the shared shutdown; nothing shows it for a disabled host.
- Remove saves the list without the host first (a save error removes
  nothing), then shuts the supervisor down and deletes the token. A
  keychain error is returned after the removal, with a message that says
  the host is gone from the list but its token could not be deleted. The
  device itself stays on the host until someone revokes it there.
- A supervisor shut down this way (`shut_down`) is final: the epoch moves,
  its link and connection are dropped so the socket closes, a connect in
  flight never adopts, and nothing is emitted after the `stopped` event.
  `add_remote` of a known id does the same to the old one.

**At start.** `hosts::app::init` runs in `setup()` and spawns
`start_enabled` on the async runtime, so it never delays or fails the
start. It connects every enabled host at once and returns when each has had
its first attempt, then emits `hosts-changed`. A host whose token cannot
be read from the keychain is left with no supervisor and the state
`failed` with "could not read the token: ...", and a user retry reads it
again. A host with no token is `refused` with `noToken`.

```mermaid
sequenceDiagram
  participant U as User
  participant W as Settings webview
  participant S as App shell
  participant K as OS keychain
  participant H as Remote skeind
  U->>W: 1. paste pairing string, address, port
  W->>S: 2. hosts_pair
  S->>K: 3. probe, write read delete a test item
  S->>H: 4. pinned TLS, POST /pair with code
  H-->>S: 5. deviceId, token, daemonId, hostName
  S->>K: 6. store token under daemonId
  S->>S: 7. save hosts.json, no token in it
  S->>H: 8. GET /ws with bearer token, then hello
  H-->>S: 9. hello reply, same daemonId
  S-->>W: 10. hosts-changed and daemon-state connected
  Note over S,H: Next start of the app
  S->>S: 11. read hosts.json
  S->>K: 12. read token by daemonId
  S->>H: 13. connect again, backoff 1 to 30 s while offline
```

Figure 6: Pair, store, connect, and reconnect at the next start. Renders
"Slice 12 as built (#987)", "Pairing, in order" and "Connecting and the
states"; the text is authoritative (non-normative). Steps: (1, 2) the user
submits the form; (3) the keychain is proven before the code is spent; (4,
5) the pinned pairing call; (6, 7) the token goes to the keychain and the
entry to the file; (8, 9) the first connection, where the hello's daemon id
is compared with the entry's; (10) the webview re-lists and follows the
state; (11 to 13) at the next start every enabled host reads its token from
the keychain and connects, retrying while it is offline.

### The commands and events

| Command | Arguments | Returns |
|---|---|---|
| `hosts_list` | none | every host in list order, as `HostView` |
| `hosts_pair` | `address`, `port` (a number), `pairingString`, `deviceName` | the new `HostView` |
| `hosts_set_enabled` | `daemonId`, `enabled` | the `HostView` |
| `hosts_remove` | `daemonId` | nothing |
| `hosts_retry` | `daemonId` | nothing |

`HostView` is `daemonId`, `name`, `address`, `port`, `keyHash`, `deviceId`,
`enabled` and `state`. `state` is the connection's `DaemonState` (the same
shape as on `skein://daemon-state`), or null for a disabled host. An
enabled host with no supervisor and no recorded failure reads as `refused`
with `noToken`, except before the start-up connect has reached it, when it
reads `connecting`.

Every command rejects with a `HostError`: `{code, message,
retryAfterSecs}`. The message is meant to be shown as it is and never holds
a token or a code. The codes:

| Code | When |
|---|---|
| `invalid_address`, `invalid_port`, `invalid_pairing_string` | the input checks; `invalid_address` is also `PairError::InvalidEndpoint` |
| `no_keychain`, `keychain_failed` | the keychain, as above |
| `key_mismatch` | the host's key is not the one in the pairing string; the code was not sent |
| `pairing_refused` | the host refused the code (single-use, 5 minutes) |
| `invalid_name` | the host rejects the device name; the code is still valid |
| `rate_limited` | the host limits this address; `retryAfterSecs` is set when the host gave one |
| `unreachable` | TCP failed, or the TLS setup failed; nothing was sent |
| `timeout` | the host did not answer in time; nothing was paired |
| `interrupted` | the connection dropped after the code was sent; the device may exist on the host |
| `server_error` | the host answered with another HTTP status |
| `protocol` | a malformed request (a bug), or an answer that could not be read; in the second case the device may exist on the host |
| `is_local`, `unknown_host` | the answered id is the local daemon's (the device was created on it; the message names it); no host has that id |
| `store_failed` | `hosts.json` could not be read or written, or the save after a pair failed |

For `interrupted` and for an unreadable answer the message tells the user
to run `skeind devices` on the host and revoke the device before pairing
again.

Two events reach the webview. `skein://hosts-changed` has no payload; it is
emitted after a pair, a changed enable state, a remove, a retry and the
start-up connect, and the webview then calls `hosts_list` again. A repeat
`hosts_set_enabled` that changes nothing emits none. The second is the
existing `skein://daemon-state`, now also carrying every remote host's
states with its `daemonId` and `isLocal: false`; the Hosts section applies
those to the matching host and ignores the local one.

### The Hosts section and the host selector

Settings, Hosts (`SettingsHosts.tsx`) lists each host with a status dot, its
address and port, a status label, an Enabled checkbox and Remove (with a
confirm that mentions the keychain token). The label and the button come
from `hostStatus`:

| State | Label | Button |
|---|---|---|
| disabled | Disabled | none |
| `connecting`, `reconnecting` | Connecting, Reconnecting | none |
| `connected` | Connected | none |
| `failed` | Offline, "Retrying by itself." | Retry |
| `stopped` | Stopped | Retry |
| `mismatch` | Version mismatch: the host is older ("run `skeind update` on the host") or newer ("update Skein") | Retry |
| `refused`, `deviceLimit` | Refused: the host has reached its device limit | Retry |
| `refused`, any other reason | Refused, with the reason's text | Pair again |

Add host and Pair again open one form: address, port, pairing string,
device name. Pair again is prefilled with the host's address and port and
an empty name. The form clears the pairing string after `pairing_refused`
or `interrupted`, because the code is spent.

The daemon-backed Settings panels sit in one group (since #1036 the daemon
pages of the Settings dialog, `settings/pages/`, which follow the selector):
default agents, the context threshold and the per-agent context limits, the
automatic context-limit nudge (`ContextNudgeRow`, moved out of the Nudges
panel), and Shell & environment (the Agents, Context and Environment pages).
The "Settings for" selector sits at the head of the daemon group in the
Settings section list (#1036) and is hidden when no host is enabled; it is
locked while the environment form has unsaved edits. Each daemon page shows
the chosen host as a chip beside its title, and switching target remounts
those pages and drops their drafts. Its options are "This computer",
then every enabled host in list order; a host that is not `connected` is
listed but disabled, with its status label as the reason. The selection is
local to the modal and not saved. If the selected host stops being enabled
and connected, the group falls back to this computer.

With a remote target the panels read and write that daemon's settings: the
group loads `spawn_settings_load` with its `daemon`, and every command
the panels send names it (`useSettingsInvoke`). Where a panel
part read a module store that mirrors the local daemon (the env-profile
store, the context nudge, threshold and limits stores), it reads the
remote daemon's loaded settings instead (`SpawnEnvPanel`, `ContextNudgeRow`),
and a remote save does not update the local env-profile rename map. The default-agent lists are asked of the remote daemon with
an empty folder, since the active room's folder is a path on this
computer. Changing the target remounts the panels, so a half-edited draft
is never saved to another host. A remote load that fails shows its error in
place of the panels. With no host enabled the group renders exactly the
local panels, as before.

What stays on this device: the branch template (moved out of
`AgentSettings` into `BranchTemplateSettings`, still in Settings), the
client-side nudge texts (`NudgesPanel`), and every other client pref. The
once-at-boot import of the old localStorage default agents
(`default_agents_import`, `defaultAgentsStore.ts`) names no daemon, so it
goes to the local one.

### Tests

- `hosts/tests.rs`: list order, upsert in place, address and port tables,
  the seven-field file, store round trip, a corrupt file named and left
  alone, the in-memory keychain, no token in a keychain error, the
  `PairError` to code table, the rate-limit JSON.
- `hosts/service_tests.rs`: the service on a fake pairer, fake connections
  and an in-memory keychain: invalid input never pairs; an unavailable
  keychain stops before the code is spent; a pair stores the token only in
  the keychain; the local daemon is refused; a re-pair replaces the entry,
  token and supervisor; a failed save restores the token; disable keeps and
  enable uses the token; no token and an unreadable keychain; remove with
  a keychain failure; the retry paths; start-up connects only the enabled
  hosts; a corrupt file connects nothing and is never overwritten.
- `hosts/service_tests/races.rs`: a remove during a pair is not undone, two
  pairs at once are both listed, a disable during a pair leaves no
  supervisor, an enabled host reads `connecting` until start-up reaches it,
  and the `is_local` and keychain-write failures name the device and
  `skeind devices revoke`.
- `daemon_conn/tests/remote.rs`: a remote's hello has no capability and its
  calls reach no seam, a call is refused even when the hello claimed one,
  the local daemon is still served, a remote with the local id is refused at
  connect and when the local id becomes known later.
  `daemon_conn/tests/set.rs`: `remote` finds a remote of the local daemon's id.
- `daemon_conn/remote.rs` (in module): every `ConnectError` has its remote
  state, only a rate limit names a floor, the wait table, the backoff
  ending at 30 s, no token in a remote config's `Debug` or a refusal text.
  `daemon_conn/state.rs`: the `refused` wire form.
- `daemon_conn/tests/remote_outcomes.rs`: each refusing error is one
  attempt and no retry loop; a mismatch is not retried; a first connect
  that is offline keeps retrying, and stops at a refusal; a rate limit
  floors the wait; a revoked and an expired close are refused and not
  reconnected; an ordinary close reconnects; the local daemon never reads a
  close reason as a refusal; a user retry leaves `refused`; removing a host
  mid-connect, connected or offline ends it with nothing emitted after;
  adding a known id shuts the old one down.
- `app/src/hosts/`: `hostErrorText`, `hostsModel` (form checks, applying
  state events, status text), `settingsTarget` (options and the effective
  target) and `remoteSettingsModel` (the `daemon` argument, stale results
  never shown).

Pairing and connecting against a real second skeind are covered by slice 5's
loopback tests below the app; there is no test in this slice that starts a
second daemon. The Hosts and selector UI have no component tests: the
logic is in the pure modules above.

### Dependencies

On Windows `app/src-tauri` also depends directly on `keyring-core` 1.1, whose
entry constructor takes the `persistence` modifier that `keyring`'s `Entry::new`
does not.

`app/src-tauri` gains `keyring` 4.2 with its default features: Credential
Manager on Windows, Keychain on macOS, the Secret Service through pure-Rust
`zbus` on Linux. `app/src-tauri/Cargo.lock` gains `keyring`, `keyring-core`,
the three platform store crates (`windows-native-keyring-store`,
`apple-native-keyring-store`, `zbus-secret-service-keyring-store`),
`secret-service` and their crypto and number helpers. Unlike #980, these
are new packages. The root `Cargo.lock` does not change.

### Differences from the sections above

- Figure 3 has `refused_revoked`, `refused_certificate` and
  `refused_version`. As built there is one `refused` state with a reason,
  and the version case is the existing `mismatch` state (kind `protocol`).
  `disabled` is not a connection state: a disabled host has no
  supervisor, and its `HostView.state` is null.
- "refused-revoked: the host answered 401" is `unauthorized`. `revoked` and
  `expired` are the 1008 close reasons. The Hosts section treats all of
  them as "Pair again". The design's `refused_certificate` is `keyMismatch`.
- The design lists three refusals. Six more exist: `expired`,
  `deviceLimit`, `wrongDaemon`, `noToken`, since #989 `badEndpoint` and since
  #1018 `tlsSetup`. `deviceLimit` has a Retry button, not Pair again, because
  a slot may free up. `tlsSetup` has a Retry button too, because the fault is
  in this app and not in the pairing.
- "Offline" is `failed` (and `reconnecting` after a drop), not its own
  state. The backoff is 1, 2, 5, 10, 30 s, the last repeating, with a
  `Retry-After` as a floor. "1 to 30 s" in Figure 3 is that table.
- "Device tokens and pairing" says the host entry goes in "the app's own
  settings". It is its own file, `hosts.json`, beside the other app data.
- Step 10 ("the client can confirm it reached the daemon it paired with")
  is the supervisor's hello check, `wrongDaemon`. It runs on every connect,
  not only the first.
- The design's rooms-dimmed cards, the status bar segment and the user
  retry out of "refused-version" as a card came with #989 (see "Slice 14
  as built (#989)"). In this slice the retry was only the Retry button in
  Settings.
- The slice text says the selector is on "the daemon-backed settings
  panels". As built the Nudges panel lost its automatic nudge row to that
  group, and the branch template left `AgentSettings`.

### Known limits

- The command lock is held across the network (a pair, a connect), so a
  slow host delays the other host commands until its attempt ends.
- The `is_local` check at pair time needs the local daemon's id, which is
  known after its first hello. Before that it is skipped, and the host entry
  that results is refused `wrongDaemon` at its first connect, or when the
  local id becomes known. A remote that connects in the instant the local
  id is stored can be seen `connected` for that instant at most.
- A pair that fails after the code was spent (`interrupted`, an unreadable
  answer, `is_local`, a failed keychain write or a failed save) can leave a
  device on the host with no token here. The message says to revoke it with
  `skeind devices revoke <id>`; the id is named where the app knows it.
- The probe shows the keychain works now, not that the next write will. A
  failed write after the code is spent returns `no_keychain` or
  `keychain_failed` with the device left on the host, as above.
- A remote host's supervisor never starts, stops or restarts that daemon:
  the launcher refuses, and `daemon_stop`, `daemon_restart` are refused for
  it as in slice 10.
- A `Retry-After` only raises one wait; it never shortens the table's.

### Left for later

- The strip grouped by host, the host badge and the devices list and revoke
  UI (#988).
- Done in #989: dimmed rooms, the host cards and the status bar segment
  for a host that is not connected, and loading a connected host's rooms.
  See "Slice 14 as built (#989)".
- The host picker for New room and the folder browser (#990).
- Remote gating of client-local path features (#991).
- The design preview tunnel (#992).

## Slice 13 as built (#988)

The strip knows which host a room is on, and Settings lists the devices of a
connected host with a revoke button. There is no `PROTO_VERSION` change: the
`devices` group (`list`, `revoke`) exists since slice 2.

### What was already done

The order of the strip (D13) came from two earlier slices, so this slice
changed none of it:

- #986: a group's key is `(daemon id, repoRoot)` (`roomSegments.ts`), so two
  hosts never share a group. `roomDrop.ts` refuses a drop across daemons.
- #989: `roomsProjection.ts` `setHostOrder` keeps the local daemon's rooms
  first, then each host's rooms in host-list order.

This slice added table tests for both: `app/src/roomStripHosts.test.ts`.

### What was added

- `app/src-tauri/src/commands/devices.rs`: `devices_list` and `devices_revoke`,
  forwarders with a `DaemonArg` over the daemon's `devices` group. There is no
  `openPairing` command: pairing starts on the host (D11).
- `app/src/hosts/devicesModel.ts` (pure: sort, row text, confirm wording, when
  the section shows) and `HostDevices.tsx`, a section in each host row of
  Settings, Hosts.
- `app/src/hosts/hostBadge.ts` (pure) and `HostBadge.tsx`, the chip on
  `RoomTab.tsx` and `GroupTab.tsx`.

### The strip across hosts

```mermaid
flowchart LR
    subgraph strip["Room strip, left to right"]
        subgraph L["Local daemon, no badge"]
            L1["Group: repo X"]
            L2["Room: repo Y"]
        end
        subgraph A["Host A, badge A"]
            A1["Group: repo X on A"]
            A2["Room: repo Z"]
        end
        subgraph B["Host B, badge B"]
            B1["Group: repo X on B"]
        end
    end
    L --> A --> B
```

Figure 8: The strip across hosts. Renders "Slice 13 as built (#988)" and
decision D13. The text is authoritative.

- A group is one repo on one daemon. The same repo on two hosts is two groups.
- Order is local rooms first, then host A, then host B, as in Settings.
- A drag moves a tab inside its own daemon's span. A drop onto another host's
  span is refused.

### The host badge

- A room of a non-local daemon shows a chip with the host's name, or the
  daemon id when the name is empty (`hostBadgeText`).
- A group tab shows it once. The tabs in the second row (the main room and its worktrees) do not repeat it: the badge is on top-row tabs only.
- A room of the local daemon has none. While the local id is still unknown
  nothing is badged, since `isRemoteDaemon` says remote only on proof.
- An offline host's dimmed tabs keep the badge.

### The devices list

- Shown only while the host is enabled and Connected (`showDevices`). It is
  collapsed, and loads when expanded.
- Own device first, then active ones by last use, revoked ones last.
- A row shows the name, "this device" for the app's own, the paired date, last
  used, expiry, the revoked date, and the number of live connections.
- Revoke asks inline first. Revoking another device disconnects it at once.
  Revoking this device disconnects this app: pair again with `skeind pair` on
  the host.
- Any device may revoke any device (D11).

### Tests

- `app/src/roomStripHosts.test.ts`: groups per daemon, local first, host-list
  order, cross-daemon drops refused.
- `app/src/hosts/hostBadge.test.ts` and `devicesModel.test.ts`.

### Left for later

- The host picker for New room and the folder browser (#990).
- The design preview tunnel (#992).

## Slice 14 as built (#989)

The app now shows a host that is not connected: its rooms stay in the
strip, dimmed, and a card says why (D6). The slice also loads a connected
host's rooms, which no earlier slice did: until now only the local
daemon's rooms were loaded, and a remote daemon's events were dropped. The
user agreed to build that here because the dimming needs rooms to dim.
`PROTO_VERSION` is still 14. The shell changed in one place (a new refusal
reason). Everything else is the webview.

### Where it lives

Shell (`app/src-tauri/src/daemon_conn/`):

- `state.rs`: `RefusedReason::BadEndpoint`, wire form `badEndpoint`.
- `remote.rs`: `classify_remote` turns `ConnectError::InvalidEndpoint` into
  `refused` with that reason.

Webview, `app/src/hosts/` (all pure unless noted):

- `hostPresence.ts`: a host's state to `live`, `hidden` or `dimmed` with a
  `HostCard` (kind, title, body, optional detail, optional command,
  action), and `hostsStatusSegment`. `detail` is the shell's raw message or
  reason (trimmed, absent when empty) for the `failed` and `stopped`
  cards. The card shows it on its own muted line under the body, so the
  sentence in `body` stays plain.
- `roomListCache.ts`: the D6 cache and `stubRooms`.
- `hostsStore.ts` and `appHostsStore.ts`: the one host-list store that
  Settings (`useHosts`) and the rooms store both read. It re-lists on
  `skein://hosts-changed` and applies `skein://daemon-state`. It starts
  its listeners with its first subscriber and stops them with its last.
- `hostRooms.ts`: `decideHostRooms`, from the old and the new host list to
  `load`, `stub`, `drop` and `forget` actions.
- `hostRoomsRunner.ts`: carries them out (loads, retries, the cache writes).
- `presenceWithLoad.ts`: a connected host whose rooms are not loaded yet is
  shown as connecting.
- `useHostUiProvider.ts`: builds the `HostUi` that App provides (hosts,
  presence, host name, `openHosts`) and the Settings section to open.
- `offlineRoom.ts`: `isOfflineRoom`, the one rule for "no daemon to talk to".
- `hostDimming.ts`: what a room's tab, group tab and two panes show.
- `HostUiContext.tsx`, `HostCardView.tsx` (+ css), `HostsStatusSeg.tsx`:
  the React side (context, the card, the status bar segment).

Also `app/src/daemonGone.ts`: `isDaemonGoneError` and `quietWhenDaemonGone`.
Cleanup calls that run at unmount (`git_watch_stop`, `harness_detach` and the
events detach calls) can reach a daemon that is already gone. The daemon
drops a closed connection's viewers, streams and watches itself, so there is
nothing to clean. These calls no longer raise an unhandled rejection when
the shell answers "not connected" or "unknown daemon". Any other error is
still logged as a warning.

Elsewhere in `app/src/`: `useHostRooms.ts` (wires the store, the projection
and the runner; called from `useRoomsStore`), `roomsProjection.ts`
(`replace`, `setHostOrder`), `roomReorderGuard.ts`, `RoomWorkspaceSlots.tsx`
(the card and the empty right pane), `RoomTab.tsx` and `GroupTab.tsx`
(dimming), `StatusBar.tsx` (the segment), `controlCenter/model.ts`
(`guardOffline`), `activeRoomView.ts` (what App renders for the active
room), `roomCreateTarget.ts` and the guards listed under "What an offline
room refuses".

### The states and what each shows

A host is `hidden` when it is disabled, `live` when it is `connected` and
its rooms are loaded, and `dimmed` otherwise. A dimmed host shows its
cached rooms and one card. The card kind, title and action come from
`hostPresence.ts`. `NAME` is the host's name.

| State | Card kind | Card title | Action | Retried by the app |
|---|---|---|---|---|
| disabled | none (rooms hidden) | none | none | not connecting |
| enabled, no state yet; `connecting` | `connecting` | Connecting to NAME | none | not applicable |
| `connected`, rooms not loaded yet | `connecting` | Connecting to NAME | none | the load is retried, see below |
| `connected`, rooms loaded | none (live) | none | none | not applicable |
| `reconnecting` | `offline` | Host offline | none | yes, by the backoff |
| `failed` | `offline` | Host offline | Retry now | yes, by the backoff |
| `stopped` | `offline` | Host offline | Retry now | no |
| `mismatch`, host protocol older | `needsUpdate` | Host needs update | Retry now, and the command `skeind update` with a Copy button | no |
| `mismatch`, host protocol newer | `newerThanApp` | Host is newer than this app | Retry now | no |
| `mismatch`, anything else | `versionMismatch` | Version mismatch | Retry now | no |
| `refused`, `revoked` or `unauthorized` | `revoked` | Access revoked | Open Hosts settings | no |
| `refused`, `expired` | `revoked` | Access expired | Open Hosts settings | no |
| `refused`, `noToken` | `revoked` | No token for this host | Open Hosts settings | no |
| `refused`, `keyMismatch` | `certificateChanged` | Certificate changed | Open Hosts settings | no |
| `refused`, `deviceLimit` | `deviceLimit` | Too many connections | Retry now | no |
| `refused`, `wrongDaemon` | `wrongDaemon` | Different host at this address | Open Hosts settings | no |
| `refused`, `badEndpoint` | `badEndpoint` | Host address not usable | Open Hosts settings | no |
| `refused`, `tlsSetup` (since #1018) | `tlsSetup` | Secure connection not set up | Retry now | no |
| `refused`, a reason this build does not know | `offline` | Host refused this device | Open Hosts settings | no |

Notes on the table:

- "Retry now" calls `hosts_retry`. As slice 12 says, that starts a new
  attempt from `stopped`, `failed`, `mismatch` and `refused`, and changes
  nothing in `connecting`, `connected` or `reconnecting`. So the
  `reconnecting` card has no button.
- The `mismatch` split reads the two protocol versions as numbers. The host
  is older when its number is lower than the app's, newer when it is
  higher. A build-string mismatch, equal numbers or numbers that do not
  parse give `versionMismatch`, whose body prints the kind and both values.
  A remote host only ever reports the protocol kind.
- The body of the `offline` card depends on the state. `failed`: `NAME
  cannot be reached. Skein retries by itself.` and the shell's message.
  `reconnecting`: `NAME cannot be reached. Skein is reconnecting by
  itself.` `stopped`: `The connection to NAME was stopped. Retry now
  connects again.` and the state's reason when it has one. Nothing retries
  a stopped connection, so its text makes no such claim. Since #1028 a
  remote host is `stopped` only after its supervisor is shut down, so a user
  should not normally see this body. A host whose daemon stops shows the
  `reconnecting` and `failed` bodies.
- A card with the action Open Hosts settings opens Settings scrolled to the
  Hosts section (see "Open Hosts settings" below).

```mermaid
stateDiagram-v2
  [*] --> disabled
  [*] --> connecting
  disabled: disabled, rooms hidden
  connecting: connecting, dimmed, card Connecting
  loading: connected, rooms loading, dimmed, card Connecting
  live: connected, rooms live
  offline: failed, reconnecting or stopped, dimmed, card Host offline
  mismatch: mismatch, dimmed, card Host needs update or newer than this app
  refused: refused, dimmed, card by reason
  disabled --> connecting: enabled
  connecting --> loading: hello ok
  connecting --> offline: unreachable
  connecting --> mismatch: protocol differs
  connecting --> refused: refusal
  loading --> live: rooms loaded
  loading --> loading: load failed, retried
  live --> offline: link lost
  live --> refused: host closes revoked or expired
  offline --> connecting: backoff, or Retry now when failed or stopped
  offline --> mismatch: protocol differs
  offline --> refused: refusal
  mismatch --> connecting: Retry now
  refused --> connecting: Retry now or pair again
  loading --> offline: link lost
  live --> disabled: disabled by user
  loading --> disabled: disabled by user
  connecting --> disabled: disabled by user
  offline --> disabled: disabled by user
  mismatch --> disabled: disabled by user
  refused --> disabled: disabled by user
```

Figure 7: A host connection's states as built, and what its rooms show.
Renders "Slice 14 as built (#989)", "The states and what each shows" and
"Loading a host's rooms"; the text is authoritative (non-normative).
Reading it: (1) a disabled host has no rooms in the strip; (2) every state
named "dimmed" shows the host's cached rooms as inert tabs and the card
named in it, and the right pane holds only a note; (3) only "connected,
rooms live" shows live rooms; (4) "loading" is a connected host whose
rooms of this connection are not in yet, which still reads as connecting,
and a failed load stays there and is tried again; (5) the arrows from
"refused" and "mismatch" are user actions, since the app never leaves those
two by itself; (6) removing a host takes it out of the diagram: its rooms
and its cache go. A reconnect after a drop goes through "offline" and then straight to
"loading", not through a second "connecting".

### The room-list cache

D6 asks for a small cache of the room list. As built it is a
`localStorage` item per host, key `skein:hostRooms:<daemonId>`, a JSON
array of `{id, name, repoRoot?}` and nothing more. No harness, status,
sign-off, folder, branch or todo is stored. The entries are in the room
order the host last reported. Archived rooms are left out. On load, only
those three fields are read from each entry; an entry with no string `id`
and `name`, anything that is not an array, and a JSON error all read as an
empty list.

- Written: whenever the host's live rooms change and the host is
  connected, but only from rooms of the current connection, never from
  stubs. An unchanged list is not written again.
- Kept: when the host is disabled. Enabling it shows the stubs at once.
- Removed: when a host that this run of the app has seen in its list
  disappears from it (`forget`).
- A write or remove that fails (a full or blocked store) is ignored: the
  result is no dimmed tabs, never an error.

No sign-off can come from the cache because it holds none, and a stub has
none to show. A stub room has no harnesses, no folder and no branch.
Nothing that reads a sign-off is mounted or asked for such a room (see
"What an offline room refuses").

### Loading a host's rooms and the stub swap

`decideHostRooms(prev, next)` compares the previous host list with the new
one and returns actions per host. Nothing is returned for a host whose
presence and connection did not change, so a renamed host reloads nothing.

| Action | When | Effect |
|---|---|---|
| `load` | the host is `connected` and this is a new connection: it was not live before, or its `instanceId` or `generation` changed | open the host's projection slot, call `db_load_rooms` with `daemon`, install the rooms |
| `stub` | the host became dimmed | replace its rooms with the stubs from the cache and close its slot |
| `drop` | the host became disabled | replace its rooms with none and close its slot; the cache stays |
| `forget` | the host is gone from the list | as `drop`, and remove the cache |

A reconnect carries a new `generation`, so it loads again. A restarted
daemon restarts its event seq, which the old watermark would drop, so the
projection slot is opened afresh each time.

The runner keeps one epoch per host. Each new action for a host makes the
older loads and retries of that host void: a load that finishes late is
discarded. A `load` for a host whose rooms of the previous connection are
still shown first swaps them back to the cached stubs. Those harnesses
belong to a daemon process that may be gone, and a command would go to the
new one. So nothing stays mounted and nothing can send input until the new
load installs. While a load runs, the host's stubs stay on screen and the
card reads Connecting, because `presenceWithLoad` treats a connected host as
`dimmed` until its rooms of this connection are installed. If the host
stopped being connected meanwhile, the stubs are shown again.

A load that fails, or whose rooms cannot be installed, shows the stubs and
is tried again while the host is still connected: after 1 s, 2 s, 5 s, and
then every 5 s. A newer action, the host going away or the hook unmounting
ends the retries. A remote host's failure never reaches the local daemon's
retry card or its #167 failure state, and the local load never waits for
a host.

The order of rooms in state is the local daemon's rooms first, then each
host's rooms in the host list's order, each daemon keeping its own order
(`setHostOrder`). The projection's `replace` and `finish` keep each
daemon's rooms in their own places. Grouping the strip by host and the host
badge are #988.

When nothing is selected once the local load is done, the first rooms to
arrive (live or stubs) get one selected by the boot pick rule (the
remembered room, else the first open one). Arriving rooms never change an
existing selection (`repairedActiveRoomId`, #1026).

### The status bar segment

`hostsStatusSegment` counts the enabled hosts whose presence is dimmed,
except those that are only connecting. So start-up shows nothing, and a
`reconnecting` host does show. A connected host whose rooms are still
loading does not count. With one host the text is `NAME: <short>`, with
several `N hosts not connected` and the title lists each. The short word is
`connecting` (never shown), `offline`, `revoked` (access revoked, access
expired and no token), `needs update`, `newer than this app`, `certificate changed`, or
`refused` (`deviceLimit`, `wrongDaemon`, `badEndpoint`, `tlsSetup` and a
plain version mismatch). A disabled host has no segment. A click opens Settings at
Hosts.

### What an offline room refuses

A room is offline when its host is not `live` (dimmed, or hidden). The rule
is `isOfflineRoom` in `offlineRoom.ts`, over a presence function that
returns null for the local daemon. As built:

- The tab is dimmed, has a tooltip `<host>: <card title>`, no badge and no
  close button. A group tab is dimmed only when every room in it is.
- The left pane is the host card, placed before the missing-folder and
  repo-mismatch cards. The right pane is a note, "Host not connected", and
  no Live Context or Review mounts, so no scope, sign-off, backfill or git
  watcher runs.
- App renders its shell for the active stub room although it has no
  harness (`activeRoomView.ts`: a room with no active harness is blank
  unless its host is offline). The titlebar, the strip, the status bar and
  the host card are how the user reaches the host again. The status bar
  hides the harness segments (kind, agent, keyboard holder, live chip) when
  there is no active harness.
- New room goes to the local daemon when the active room's host is not live
  (`createTargetDaemon` takes the presence function), so it never aims at a
  host that cannot take it.
- Not sent for an offline room: archive (`closeRoom`), retire of a
  mismatched room, rename, the gate recheck on activating a room
  (`useActiveRoomFolderCheck.ts` calls the check, which refuses), a drag
  reorder (`liveRoomOrder` refuses an order for an offline daemon, and one
  that drags an offline room), todo writes, and the reported-status read.
  A todo write that is already queued for the room is dropped, not sent
  later (`todoWrites.ts`), and adding a room todo shows the toast "Host not
  connected, todo not added".
- The Control Center sets no fetch for an offline room and
  `guardOffline` sets its sign-off, last status and branch to none, so it
  ranks without them.

A stub room has no harnesses, so no terminal, feed or files content
exists for it either.

### Open Hosts settings

The card button and the status bar segment call `openHosts` from
`HostUiContext`. `useHostUiProvider` sets a `settingsPage` of `hosts` and
opens Settings. Since the move to `hosts/useHostUiProvider.ts` that hook
holds the request, not `App.tsx` itself. `SettingsDialog` takes it as
`initialPage` and opens on the Hosts page. The request is cleared when
Settings closes, so any other way of opening Settings starts on the
default page.

### Tests

Rust (`app/src-tauri`):

- `daemon_conn/remote.rs` (in module): `InvalidEndpoint` classifies as
  `refused` / `badEndpoint`, and no refusal message holds "token", "code"
  or "hash". `daemon_conn/state.rs`: the `badEndpoint` wire form.
- `daemon_conn/tests/remote_outcomes.rs`: an `InvalidEndpoint` is one
  attempt and no retry loop; a user retry leaves a protocol mismatch;
  removing a refused host ends its supervisor.
- `hosts/service_tests.rs`: disabling a refused or a mismatched host ends
  its supervisor and the view has no state.

Webview (vitest, no DOM):

- `roomCreateTarget.test.ts`: New room goes local for a local, an offline
  or no active room, and to a live host's own daemon.
- `activeRoomView.test.ts`: the shell for a stub room, blank otherwise.
- `hosts/hostPresence.test.ts`: connected, disabled, connecting, failed,
  reconnecting (no action) and stopped (own body, Retry now); each refused reason; the older, newer and
  fallback mismatch; the status segment.
- `hosts/presenceWithLoad.test.ts`: a connected host with no load reads as
  connecting; every other presence is unchanged.
- `hosts/hostRooms.test.ts`: the load, stub, drop and forget decisions over
  a host's life, at boot, for a refused host with a new reason, and per host.
- `hosts/hostRoomsRunner.test.ts`: a load installs live rooms and writes
  the cache; stubs never write it; a failed load falls back to stubs; the
  1, 2, 5, 5 s retries, their cancel and disposal; a superseded load is
  discarded; drop keeps and forget removes the cache.
- `hosts/roomListCache.test.ts`: the round trip, only three fields,
  corrupt input, removal, inert stubs.
- `hosts/hostDimming.test.ts`, `hosts/offlineRoom.test.ts`,
  `roomReorderGuard.test.ts`: which room is dimmed and refused.
- `hosts/hostsStore.test.ts`: unknown until the first list, one start for
  many subscribers, a failed list keeps the old one.
- `roomsProjectionHosts.test.ts`: `replace` and the room order across
  daemons.
- `controlCenter/offline.test.ts`: `guardOffline`.

There is no component test. The React files (`HostCardView`, `HostUiContext`,
`HostsStatusSeg`, the tabs and slots) and the guards inside the hooks
(`useRoomsArchive`, `useHarnessActions`, `useRoomsRepoIdentity`,
`useRoomStripNav`, `useAppBackgroundWiring`, `useHostRooms`) are not
reached by a test; only the pure rules they call are.

### Differences from the sections above

- Figure 3 is kept. As built there is no `refused_revoked`,
  `refused_certificate` or `refused_version` state: see Figure 7 and slice
  12. A connected host is split into "rooms loading" and "rooms live".
- D6 says the cache holds "ids, names, order and repo group". As built the
  order is the array's order, and the repo group is `repoRoot`.
- D6's card list (offline, revoked, needs update) grew to ten kinds, one per
  row of the table above.
- The mismatch card names the two protocol versions, as "Version skew"
  asks, but not build strings.
- Slice 12 retried `InvalidEndpoint` as `failed`. A bad address or key
  cannot come right by waiting, so it is now refused.
- Slice 14 did not name loading a remote host's rooms. It is built here:
  `db_load_rooms` with `daemon` on each new connection.
- The status bar of an offline room shows no branch and no cwd. A stub holds
  only an id, a name and a repo root, and `liveBranches` can still hold the
  branch from when the host was connected. The bar shows the hosts segment,
  plan usage and the urgent segment only.
- Decisions confirmed on 2026-12-20: a disabled host's rooms are hidden;
  the needs-update card shows the plain command `skeind update`.
- A disabled host is hidden, not dimmed, and has no status bar segment.
  `isDisabled` in `hostPresence.ts` is the one place that decides it, so a
  dimmed "disabled" card is a change in one function.

### Known limits

- A host removed while the app was closed leaves its cache entry. `forget`
  fires only for a host the app saw in its list in the same run.
- A `stopped` connection is never retried by the app. Its card offers Retry
  now. For a remote host `stopped` follows a shutdown (since #1028 an
  announced stop does not lead there).
- A remote host stopped on purpose shows Host offline and is retried until
  it is disabled or removed (#1028).
- The `reconnecting` card has no button, because the backoff already runs
  and Retry now would change nothing.
- A connected host whose room load keeps failing stays on the Connecting
  card and the stubs, with retries every 5 s, and no message says why
  (the failure goes to the log).
- The cache lives in the webview's `localStorage`: it is per app profile
  and is cleared with the webview's data.

### Left for later

- The strip grouped by host, the host badge and the devices UI (#988).
- Done in #990: the New room host picker and the folder browser. See
  "Slice 15 as built (#990)".
- Remote gating of client-local path features (#991).
- The design preview tunnel (#992).

## Slice 15 as built (#990)

New room can now target a paired host, and a room on a host can pick its
folder in the app. `PROTO_VERSION` is still 15: the daemon's `workspaces`
requests (#981) were enough, and the daemon did not change. The shell gained
two forwarders. Everything else is the webview. Before this slice every New
room probe and the worktree write went to the local daemon, and only the
create itself followed `createTargetDaemon`.

### Where it lives

Shell: `app/src-tauri/src/commands/workspaces.rs` has `workspaces_list`
and `workspaces_browse`, both taking `daemon` (`DaemonArg`) and forwarding
`WorkspacesRequest::List` and `Browse {path}`.

Webview:

- `hosts/workspaces.ts`: the two invoke wrappers (`listWorkspaces`,
  `browseWorkspace`), the DTO mirrors, `browseRefusal` (wording for the
  daemon's bare refusal codes) and `parentWithinRoot`.
- `hosts/useHostWorkspaceRoot.ts`: a host's root as `na`, `loading`, `root`,
  `none` or `error`, for Settings.
- `newRoomHosts/` (New room, mostly pure): `hostOptions.ts`
  (`buildHostOptions`, `showHostPicker`), `useHostOptions.ts` (the host list
  and presence, then `workspaces_list` for each live enabled host),
  `hostChoice.ts` (`startingFolder`, `worktreeRootProblem`, `targetProblem`,
  `pathScopeWording`), `hostPaths.ts` (`isUnderRoot`), `scopedMemory.ts` and
  `useScopedMemory.ts` (per-daemon remembered choices), `useNewRoomHost.tsx`
  and `NewRoomHostField.tsx` (the field).
- `hostFolder/`: `HostFolderPicker.tsx` with `WorkspacesView.tsx`,
  `BrowseView.tsx` and `hostFolderModel.ts` (the reducer), and
  `useRoomFolderPick.tsx`, which `MissingFolderCard` and `RepoMismatchCard`
  call.
- `useNewRoomTarget.ts` (the form's target daemon), `useFolderInspect.ts`
  (the folder check, split out of `useNewRoomForm.tsx`), `useRecentMenu.ts`
  and `creationFailure.ts` (also split-outs for the size limit).
- Changed: `roomCreateTarget.ts` (`initialNewRoomTarget`),
  `worktreeRoom.ts` (`worktreeGitFor(daemon)` replaces
  `defaultWorktreeGit`), `useWorktreeProbe.ts`, `harnessCreation.ts`
  (`roomCreated`), `useHarnessCreation.ts` (`CreateRoomArgs.daemon` wins over
  `createTargetDaemon`), `prefs.ts` (`NewRoomMemory.hosts`),
  `settings/pages/AgentsPage.tsx` and `SettingsAgents.tsx`.

### The flow

Figure 8 renders this section for a remote target; the text is
authoritative. It is not normative.

```mermaid
sequenceDiagram
    participant U as User
    participant W as Webview
    participant H as Chosen host daemon
    Note over W: The local daemon is not involved
    U->>W: pick a host
    W->>H: workspaces.list
    H-->>W: root and checkouts
    U->>W: pick a folder
    W->>H: workspaces.browse
    H-->>W: sub-folders
    W->>H: git_inspect_folder
    W->>H: list_harness_agents
    W->>H: git_propose_worktree_path
    W->>H: git_add_worktree
    W->>H: rooms_execute CreateRoom
    H-->>W: rooms-changed event
```

1. The picker is shown only when there is a host besides this computer.
   Its options are built by `buildHostOptions`: "This computer" first, then
   each enabled paired host. A host that is not connected, has no workspace
   root (the D18 wording, "no workspace root on this host"), is still being
   asked, or whose `workspaces_list` failed is listed but disabled, with the
   reason in the option text.
2. The form owns the target (`useNewRoomTarget`). Its start value is
   `initialNewRoomTarget`, the rule of `createTargetDaemon` that returns
   `null` instead of throwing when the local id is not known yet. A folder
   opened from outside still targets the local daemon (#991).
3. The starting folder is set by `startingFolder`. For a remote host it is
   that host's remembered last folder when it lies under the root, else the
   root. A path from one host is never carried to another. For the local
   daemon it is the remembered folder, else the default as before.
4. Browse: for a remote target it opens `HostFolderPicker`, the host's
   checkouts first and Browse second, never above the root. The local target
   keeps the native dialog (D14). The same picker serves `MissingFolderCard`
   and `RepoMismatchCard` for a remote room, through `useRoomFolderPick`.
5. Every probe (`git_inspect_folder`, `list_harness_agents`,
   `git_propose_worktree_path`), the one write (`git_add_worktree`, built by
   `worktreeGitFor(daemon)`) and the create (`CreateRoomArgs.daemon`) carry
   the target. A probe result for an earlier target is dropped like one for an
   earlier folder.

### The worktree path and the root

The proposed worktree path must lie under the host's workspace root.
`worktreeRootProblem` checks it in the webview, lexically (`isUnderRoot`: `/`
and `\` alike, trailing separators ignored, case-sensitive, no disk), and
shows an early notice. The daemon's remote path rules (#982) remain the
enforcement. Consequence: the proposal is `<repo>-wt/<slug>`, a sibling of the
checkout. For a checkout at `<root>/repo` that is `<root>/repo-wt/<slug>`,
inside the root, and fine. The proposal falls outside the root only when the
workspace root itself is the checkout (the sibling is then beside the root);
worktree mode is then refused and the user must use the current branch. A daemon refusal for scope (`no_workspace_root`,
`outside_workspace_root`, `outside_remote_scope`) is shown in plain words by
`pathScopeWording`.

### Remembered choices

`NewRoomMemory` in the `newRoomMemory` pref keeps its top-level `last` and
`folders` for the local daemon, so nothing is migrated. A remote daemon's
choices are in `NewRoomMemory.hosts`, by daemon id. Reads and writes go through
`scopedMemory.ts` only, so a create folds into one daemon's entry and leaves
the others as they were.

### Settings

With a remote host selected, the Default agents panel asks
`list_harness_agents` about that host's workspace root
(`useHostWorkspaceRoot`), instead of the empty folder it used before. A host
with no root keeps the short list and the panel says why. #987 deferred this.

### Differences from the sections above

- "Workspaces and the folder browser" says `default_cwd` for a remote host is
  the workspace root. Since #1022 the daemon answers that to a remote
  connection, with the same string as the `root` of `workspaces.list`, and
  refuses with `no_workspace_root` when it has no root. A local connection
  still gets the home directory. The webview keeps its own rule
  (`startingFolder`) as the fallback for older hosts.
- The same section says the proposed worktree path must fall under the root.
  As built that is a lexical check in the webview, as an early notice; the
  daemon's #982 rules still decide.
- Slice 15 in "Slices" lists the probes and the write to the chosen daemon.
  The create, the agent probe and the repo checks follow the form's target
  too, through the one value in `useNewRoomTarget`.
- The host picker reads the host list and presence from the app's host
  store (#989), and asks `workspaces_list` once per host that becomes live.

### Known limits

- A workspace root that is itself the checkout cannot use worktree mode (see
  above).
- The worktree-folder-exists check cannot run for a proposal outside the root:
  the host refuses the inspect (`outside_remote_scope`). The proposal is kept
  so the root check still shows its message, and "exists" reads as unknown.
- The root check is on strings. It does not resolve symlinks or case on the
  host.
- The picker does not offer a host that is not connected; there is no
  waiting for it.

### Left for later

- The strip grouped by host, the host badge and the devices list and revoke
  UI (#988).
- The design preview tunnel (#992).

## Slice 16 as built (#991)

Features that use a path on this computer are now gated by the host of the
room they act on. A local room behaves as before. `PROTO_VERSION` is 15: the
`fs` group gains two requests, `resolvePaths` and `pathInRoom`, with golden
tests in `skein-proto` `request/tests.rs`.

### Where it lives

- `skein-proto` `request/fs.rs`: `FsRequest::ResolvePaths {cwd, candidates}`
  and `FsRequest::PathInRoom {root, path}`, named `fs.resolvePaths` and
  `fs.pathInRoom`.
- `skein-daemon` `fs/terminal_paths.rs` (tests in `fs/terminal_paths/tests.rs`):
  `resolve_paths_impl` and `path_in_room_impl`. `path_in_room_impl` is the old
  app-side `files_path_in_room`, moved. `dispatch/fs.rs` calls both on the
  blocking pool.
- `skein-daemon` `dispatch/remote_scope/claims.rs`: the claims of the two
  requests (below).
- `app/src-tauri` `terminal_paths.rs`: `resolve_terminal_paths` and
  `open_terminal_path`. `commands/fs.rs`: `files_path_in_room`, now a
  forwarder.
- `app/src`: `terminalPathLinks.ts` and `pathClick.ts` (links),
  `terminalDrop.ts` and `useTerminalDrop.ts` (drop), `localDaemon.ts`
  (`isRemoteDaemon`), `filesControl.ts` and `designOpen.ts` (open in room),
  `argvFailure.ts` (`reportRoomNotice`), `roomCreateTarget.ts`,
  `useRoomStripNav.ts`, `useOpenRequests.ts` and `AppOverlays.tsx` (New room
  from an opened folder).

### What is gated

```mermaid
flowchart LR
    subgraph here["This computer"]
        DROP["File drop on a terminal"]
        LINK["Resolve a path link"]
        CLICK["Click on a path link"]
        OPENER["OS opener"]
        OUT["skein shim or open link"]
        NEW["New room from the folder"]
        LOCALRES["Resolved here"]
        INS["Path inserted"]
        LOCALD["Local daemon"]
        X1["Refused: nothing inserted"]
        X2["Refused: local_only"]
        X3["Notice, no open"]
    end
    subgraph host["The room's host"]
        RES["fs.resolvePaths"]
        PIR["fs.pathInRoom"]
        VIEW["Files or Design harness"]
    end
    DROP -->|local room| INS
    DROP -->|remote room| X1
    LINK -->|local room| LOCALRES
    LINK -->|remote room| RES
    CLICK --> PIR
    PIR -->|file in the room| VIEW
    PIR -->|no, local room| OPENER
    PIR -->|no, remote room| X3
    OPENER -->|local daemon| OK["File opened"]
    OPENER -->|any other daemon| X2
    OUT -->|rooms of the local daemon only| LOCALD
    LOCALD --> NEW
    NEW -->|always| LOCALD
```

The diagram renders this section; the text is authoritative.

| Feature | Local room | Remote room | Where it is enforced |
|---|---|---|---|
| File drop into a terminal | Inserts the dropped paths, behind the daemon's `insert` gate. | Refused in the drop overlay; nothing is inserted. | `terminalDrop.ts` `remoteDropRefusal`, read by `useTerminalDrop.ts` for the overlay and again on the drop. |
| Terminal path link: which text is a link | The app stats the candidates on this disk, any path. | `fs.resolvePaths` on the host: only paths that exist inside a stored room folder. | `terminal_paths.rs` `resolve_terminal_paths` (by the `daemon` argument); host side `fs/terminal_paths.rs`. |
| Link click, in the room's Files or Design harness | `fs.pathInRoom` answers; a file in the room opens in Files (`.html` and `.htm` in Design). | The same, on the host's disk. | `filesControl.ts`, `designOpen.ts`, `commands/fs.rs`; host side `path_in_room_impl`. |
| Link click, OS opener | Cmd or Ctrl opens externally, and a declined Shift click falls back to it. | Never used. Both click styles try the room; a decline shows a toast (`REMOTE_PATH_NOTICE`). | `pathClick.ts` `pathClickStep`; `terminalPathLinks.ts`; and `open_terminal_path` refuses any daemon but the local one with `local_only`. |
| `skein <path>` and `skein://open` | Matched against the local daemon's rooms. | Never matched: a path on this computer names no remote room. | `open_request/take.rs` reads the local daemon's rooms only (as before); the shim is unchanged. |
| New room from an opened folder | Created on the local daemon. | Created on the local daemon, even when the active room is remote. | `roomCreateTarget.ts` `createTargetDaemon(.., fromLocalFolder)`. `useOpenRequests.ts` marks the folder local, `useRoomStripNav.ts` keeps it in the seed and `AppOverlays.tsx` passes it on. |

A room counts as remote only when the local daemon's id is known and the
room's daemon differs (`isRemoteDaemon`). Until the id is known, a room is
treated as local, so a feature is refused only on proof.

### The requests

`fs.resolvePaths {cwd, candidates}` answers one JSON array, the same length
and order as `candidates`. An entry is `null` or the absolute path:

- `cwd` must be in scope (`ensure_room_scope`), else the request is an error,
  like the other fs requests.
- A relative candidate resolves against `cwd`, a `~/` or `~\` one against the
  host user's home directory, an absolute one stands alone.
- Each candidate is first checked lexically against the stored room folders,
  with no disk access: `.` and `..` are resolved on the text (a `..` above
  the root refuses), `\\?\C:\` reads as `C:\`, and the comparison is per
  component, case-insensitive on Windows only. Both the stored and the
  canonical spelling of each folder count. A candidate outside every folder is
  `null` and is never stat'ed or canonicalized, so a UNC or device path makes
  no outbound connection from the host.
- A candidate that passes is canonicalized, which doubles as the exists
  check, and its canonical form must be inside a canonical room folder. An
  entry is `null` for a path that does not exist, is not absolute, or fails
  either check. The reply is no existence oracle for the rest of the disk.
- The room folders are loaded once per request. A room whose folder is a
  filesystem root (`/`, `C:\`, a bare UNC share root, by either spelling)
  is skipped, as in slice 7: it would put the whole disk in scope.
- Entries from the 65th on are `null`.
- The path is returned as resolved, not canonicalized: on Windows the
  canonical form is a `\\?\` path some handlers refuse.

`fs.pathInRoom {root, path}` answers `null` or a string. `root` must be in
scope. Both sides are canonicalized, so links and case compare equal. The
answer is the `/`-joined path relative to `root` when `path` is an existing
regular file under it, else `null` (a directory, `root` itself, a path
outside it, a missing path).

The claims, in `claims.rs`: `resolvePaths` claims `cwd` only, so one
candidate outside every room does not refuse the batch; the handler answers
`null` for it. `pathInRoom` claims `root` and `path`. A remote origin is
refused by the slice 7 gate with the codes in that section.

### In the app

- `files_path_in_room` is a forwarder for every daemon, so a local room is
  checked by the local daemon too. The `daemon` argument is the room's.
- `resolve_terminal_paths` answers the local daemon in the app itself, as
  before: this disk, any path, not scoped to the room (an agent's screenshots
  live outside the worktree). For a remote daemon it forwards
  `fs.resolvePaths`. It never stats a remote path locally.
- `open_terminal_path` is refused `local_only` before the opener is reached
  when the daemon is remote or unknown. If the webview still reads a remote
  room as local (the short window at startup before the local id is known),
  that refusal reaches the click, which shows the same "on another host"
  toast (`isLocalOnlyRefusal` in `pathClick.ts`).
- A click on a link in a remote room tries `openInRoomFiles` (or
  `openInRoomDesign` for `.html` and `.htm`). If it opens, nothing else
  happens. If it declines or fails, `reportRoomNotice` shows an info toast in
  that room.
- A New room seeded from an opened folder passes `fromLocalFolder`, so
  `createTargetDaemon` returns the local daemon whatever room is active. If
  the local id is not known yet it falls through to the normal rule.

### Tests

- `skein-proto`: golden JSON and `name()` for both requests, and the
  `PROTO_VERSION` literal in the hello golden tests.
- `skein-daemon`, `fs/terminal_paths/tests.rs`: absolute, relative, `~/`,
  directory and missing candidates; only candidates inside a room kept; the
  64-candidate cap keeps the length; a `cwd` outside every room is refused; a
  symlink (Unix) or directory link (Windows, symlink or junction) out of the
  room gives `null`; out-of-room and `..` candidates are `null` whether or not
  they exist; UNC and device candidates are `null`; the lexical gate table
  (per OS); a room stored under a non-canonical spelling; a `~/` whose home is
  outside every room; a filesystem-root room contributes no roots while a
  neighbouring room still resolves, and the root detection table; the
  `pathInRoom` cases.
- `skein-daemon`, `dispatch/remote_scope/family_tests.rs`: one remote refusal
  per request, and that a batch with an outside candidate is not refused.
- `skein-daemon`, `dispatch/group_tests.rs`: both requests through the
  dispatcher.
- `skein-daemon`, `transport/net/tests/client_fs.rs`: both requests from a
  real `skein-client` connection over loopback `wss`. An in-room candidate is
  linked, an outside, a missing and a `..` candidate are `null`, `pathInRoom`
  answers the relative path, and a `cwd` or a `path` outside every room is
  refused `outside_remote_scope`.
- `app/src` vitest: `pathClick`, `terminalDrop`, `terminalPathLinks`,
  `roomCreateTarget`, `localDaemon`, `filesControl` and `designOpen`.
- `app/src-tauri`, `terminal_paths.rs`: a remote or unknown daemon never
  reaches the opener (`local_only`), the route follows the daemon and errors
  on an unknown one, and the local resolve keeps order and the cap.

### Differences from the sections above

- The slice text says the drop is "refused with a notice". As built the
  refusal is the drop overlay's reason text and the drop inserts nothing; no
  toast is shown.
- The slice text says open-from-outside and the shim are "limited to local
  rooms". Nothing had to change in Rust: `open_request/take.rs` already read
  only the local daemon's rooms. The change is on the New room path, which
  used to follow the active room's daemon.
- `resolve_terminal_paths` for the local daemon stays in the app and is not
  scoped to a room. Only the remote answer is scoped.
- `files_path_in_room` is also scoped now for a local room: its `root` must be
  a stored room folder.

### Known limits

- Dropping a file into a remote room's terminal is refused. There is no
  upload.
- `~/` in a remote room's output resolves against the host user's home
  directory. A path in a remote room that is outside every room folder is
  not a link, even for a file the user could read.
- A relative path resolves against the harness's spawn `cwd`, as for a local
  room.
- A remote room opened before the local id is known is treated as local until
  the id arrives. A drop is then not refused in the overlay, and a click
  tries the opener. The app still refuses the opener for a remote daemon
  with `local_only`, since it routes by the daemon, not by that id, and the
  click shows the "on another host" toast. File drop has no Rust backstop in
  that window: a drop into a remote room is inserted as for a local one.
- A symlink or junction that already exists inside a room and points to a
  network location is still followed by the canonical check.
- On a case-insensitive macOS volume a candidate whose case differs from the
  stored and the canonical spelling of the room folder reads as `null`.
- The Unix symlink test does not run on Windows, and the junction test does
  not run on Unix.

### Left for later

- Upload on file drop (backlog, slice 20).
- The design preview tunnel (#992).
- One resolve path through the daemon for every room, with local rooms
  keeping links outside the room and the OS opener (#1016).

## Slice 17 as built (#992)

A remote room's design preview now renders in the design pane. The app runs a
loopback forwarder and pulls each file from the room's host with a new
request, `design.fetch`. A local room keeps its direct loopback URL.
`PROTO_VERSION` is 16.

### Where it lives

- `skein-proto` `request/design.rs`: `DesignRequest::Fetch {room_id, path,
  query, offset}`, named `design.fetch`. `design_fetch.rs`: the reply codec
  (`DesignFetchMeta`, `encode_design_fetch`, `decode_design_fetch`,
  `DESIGN_FETCH_CHUNK`). Golden tests pin the request JSON and the codec bytes.
- `skein-daemon` `design/serve.rs`: `serve_path` and `Served`, the loopback
  route's own serving logic with no axum in it. `dispatch/design_fetch.rs`
  (tests in `design_fetch_tests.rs`): the handler.
  `dispatch/remote_scope/claims.rs`: the claims row.
- `app/src-tauri` `design_forward/`: `mod.rs` (`DesignForward`, the managed
  state, and `SetBackend`), `tokens.rs`, `serve.rs` (the HTTP side, the `Backend`
  seam, the chunk loop) and `tests.rs`. `design/commands.rs`:
  `design_preview_base`. `commands/link.rs`: `DaemonArg::id`.
  `hosts/app.rs`: forget on host removal. `setup.rs` manages the state before
  `hosts::app::init`.

### The request and its reply

`design.fetch {roomId, path, query, offset}`. `path` is relative to the room
folder and already percent-decoded; `query` is the raw query string, or null;
`offset` is where the chunk starts. It is a plain request, not a stream, and
the reply is `Reply::Bytes`: a 4-byte big-endian length of the JSON meta, the
meta, then the body chunk to the end of the payload. The meta has `status`
(what the loopback route would answer), `contentType` (the only header
carried; the standard ones belong to whoever serves HTTP), `totalLen` (the
length of the whole served body, after any HTML rewrite), `offset` and
`digest` (of the whole served body). The body chunk is at most
`DESIGN_FETCH_CHUNK`, 1 MiB. A decoder refuses a meta over 16 KiB or a
truncated payload.

The reply is raw bytes rather than JSON, so a chunk is not base64 text, and it
is a request rather than a stream, so one large asset cannot fill the
connection's stream backlog and close it. The client pulls the next offset
when it wants it, which is the flow control.

### What the daemon does

`fetch` checks the room exists (`room_root`; an unknown room is an error
reply), then calls `serve_path` with the room's preview token. `serve_path` is
the code the loopback route used, moved out of the axum handler: the loopback
route now calls it and turns the result into a response, so both answer the
same bytes (a test compares an HTML entry from both). The route and its URL
are unchanged.

Every chunk re-reads and re-renders the file; nothing is cached between
pages. A file that changes between two pages shows as a different `digest`
or `totalLen`, and the client decides what to do (below). An `offset` past the
end is an error reply; an offset at the end is an empty chunk.

A path the preview refuses, including one with `..` or an absolute path, is
not a request error: `resolve_under` refuses it and the reply is a normal
`status: 404` with an empty body, as the loopback route answers. A file over
`MAX_SERVED` (32 MiB) is `413` the same way.

### The remote-scope claims

`claims.rs` has a row for `design` (it was a blanket empty claim). `Fetch`
claims no client path, because `path` is relative and the handler checks it
with `resolve_under`, never joining it outside that check. It claims the
room's folder instead: the row returns `Claim::RoomFolder(room_id)`, and the
gate's `check_paths` looks up the room's stored cwd and runs the ordinary scope
check on it. For a Remote origin a room stored at a filesystem root is refused
`outside_remote_scope` (`no_workspace_root` when the daemon has no workspace
root) and a relative cwd is refused `not_absolute`. An unknown room or an empty
cwd passes the gate, so the handler's own "unknown room" error shows. A Local
origin is unchanged. Test `design_fetch_needs_the_room_folder_in_the_remote_scope`
covers the refusals; a second case sends an in-room, a `..` and an absolute
out-of-room path from a Remote origin: the gate refuses none, and the handler
answers 200 for the first and 404 for the others.

All three requests that read under a room's folder (`fetch`, `listEntries`,
`watchStart`) carry `Claim::RoomFolder`; the latter two predate this slice and
were fixed in it, with the same refusals (test
`design_list_entries_and_watch_start_need_the_room_folder_in_the_remote_scope`).
`previewBase` still claims nothing: it only mints a URL.

### The app forwarder

```mermaid
sequenceDiagram
    participant W as Webview iframe
    participant F as App forwarder
    participant S as skeind
    participant R as resolve_under and serve_path
    Note over W,F: Local daemon: design_preview_base returns the daemon's own loopback URL, no forwarder
    W->>F: GET /preview/TOKEN/app.js
    F->>F: Host equals 127.0.0.1 and port, else 403
    F->>F: TOKEN gives daemon and room, else 404
    F->>S: design.fetch offset 0 (pinned TLS connection)
    S->>S: remote scope check, room exists
    S->>R: path and query
    R-->>S: status, type and body
    S-->>F: meta and first 1 MiB
    F->>S: design.fetch offset 1 MiB
    S-->>F: next chunk, same digest
    F->>S: design.fetch offset 2 MiB and so on until totalLen
    S-->>F: last chunk
    F-->>W: one HTTP response with the whole body
```

Figure 8: A remote room's preview request, and where the local room differs.
Renders "Slice 17 as built (#992)", "The app forwarder" and "The request and
its reply"; the text is authoritative (non-normative).

1. `design_preview_base` asks the room's daemon `previewBase` first (so an
   unknown room still errors there). For the local daemon, and for no `daemon`
   argument, it returns that answer unchanged. For a remote daemon it returns
   the forwarder's URL, `http://127.0.0.1:<port>/preview/<token>/`. A daemon
   id that does not resolve is an error.
2. The forwarder is `DesignForward`, managed in `setup.rs`. It binds
   `127.0.0.1` on an ephemeral port the first time a remote room asks, never
   at start, so a bind failure is the error of that command and not of the
   launch. It runs on the app's runtime. If the server task has finished,
   the next `base_url` binds again on a new port and keeps the token map.
3. A token is 256 bits (two UUIDs), one per (daemon id, room id), the same for
   the life of the process. The map is in memory, is never logged and has no
   `Debug`. A request names only the token: the daemon and the room come from
   the map, never from the path or the query.
4. A `Host` header that is not exactly `127.0.0.1:<its port>` is answered 403
   before anything else looks at the request. This is the guard against DNS
   rebinding: a page on a name that an attacker points at 127.0.0.1 would
   otherwise reach the forwarder with that name as its origin. An unknown token
   is 404, and so is a token whose daemon is not remote now. Nothing is
   asked of a daemon in any of these cases.
5. The forwarder asks for offset 0, then for `received` bytes onward until the
   body is `totalLen` long, and answers one HTTP response with the daemon's
   status, its content type and the whole body. Every reply, the errors and
   the fallback included, carries `Cache-Control: no-store`,
   `Access-Control-Allow-Origin: *` and `X-Content-Type-Options: nosniff`;
   `OPTIONS` answers 204, as the loopback route does.
6. The guards on that loop:
   - A page whose `digest` or `totalLen` differs from the first page means the
     file changed: the download restarts from offset 0, once. A second change
     is 502.
   - A `totalLen` over 32 MiB (the daemon's own cap) is 502, so a host cannot
     make the app buffer without bound.
   - A page at another offset than asked, more bytes than `totalLen`, or an
     empty page before the end is 502.
   - A request that fails, a reply that is not bytes or does not decode, and a
     connection that closes mid-download are 502. The log line names the
     daemon and the reason, never the token.
   - A daemon's own 404 or 413 for a refused path passes through as that
     status. `checked_status` lets only 200 to 599 through, except 204 and
     304; any other status from the host is 502 with an empty body.
7. Removing a host (`hosts/app.rs`, `remove`) calls `forget_daemon` first, so
   the host's tokens stop answering.

### Client calls from a remote daemon

This slice turned on no capability. The hello to a remote daemon still
advertises none, and every daemon-to-client call (`design.*`, `files.dirty`,
screenshot capture) from a remote daemon is still refused at once: the tunnel
is app-to-daemon requests only, and the daemon never calls back. So the design
pane verbs of the agent API (`get_design_state`, `open_design_entry`,
`show_element`, `invoke_element`, `show_changes`, `show_design_pane`) and
`get_design_screenshot`, called by an agent on a remote host, still answer as
they do with no client attached. That is deliberate: they need the app's
webview, and a remote daemon is not served it. The preview renders on this
computer; the agent cannot drive or capture it.

### Tests

- `skein-proto`: golden JSON and `name()` for `design.fetch`, the codec bytes
  pinned and round-tripped (empty body, no content type), a truncated,
  oversized and invalid meta refused, and the `PROTO_VERSION` literal in the
  hello golden tests.
- `skein-daemon`, `dispatch/design_fetch_tests.rs`: a traversal path is a 404
  with an empty body; a large file comes back in chunks that reassemble
  exactly; an unknown room and an offset past the end are errors; an HTML
  entry equals what the loopback route serves.
- `skein-daemon`, `dispatch/remote_scope/family_tests.rs`: the claims row, as
  above.
- `skein-daemon`, `transport/net/tests/client_design.rs`: `design.fetch` from a
  real `skein-client` connection over loopback `wss`. A small file comes back
  whole, a large file is pulled by offset, a `..` path is a 404 with an empty
  body and an unknown room is an error reply.
- `app/src-tauri`, `design_forward/tests.rs`, over a real loopback listener
  with a fake daemon: a small file with its type and the standard headers; a
  percent-encoded path sent decoded; a large asset pulled in pages and
  byte-exact; a wrong `Host` refused and asking nobody; an unknown token and a
  local daemon's token answered 404 and asking nobody; the fallback and the
  preflight; the daemon's 404 passed through; a digest change restarting once
  and succeeding; a file that changes every time 502; a backend error, an
  oversized file and a short page 502; a status the host may not send is 502
  and the others pass; the token map (stable per pair, distinct across pairs,
  forgotten per daemon); and `base_url` starting the server once and binding
  again after it has finished.

### Known limits

- Each chunk re-reads and re-renders the whole file on the host
  (`dispatch/design_fetch.rs`), so a file near the 32 MiB cap costs about its
  size times its chunk count in reads. Nothing is cached between chunks.

### Known limits

- Each page re-reads the file, so a large asset costs one read per MiB on the
  host.
- A preview file over 32 MiB is not served, as with the loopback route.
- The forwarder sends no range or conditional handling; every request is a
  full pull.
- While a host is not connected, a request to its preview fails 502 from the
  link. Its tokens survive a reconnect, so an open iframe works again once the
  link is back.

## Slice 19 as built (#994)

`skeind update [--version X] [--identifier ID] [--data-dir DIR]` replaces the
host's package in place and has the service manager restart it. It runs on
the host as the daemon's user. `PROTO_VERSION` did not change: the command
uses the existing `daemon` requests (`status`, `stop`).

### Where it lives

`crates/skeind/src/update/`:

- `mod.rs`: the embedded update key (from `build.rs`).
- `verify.rs`: the minisign check and the trusted comment check.
- `version.rs`: parsing and comparing versions, and the target decision.
- `package.rs`: the host package layout checks and the archive name.
- `fetch.rs`: the HTTPS downloads, the size caps, the redirect rule and
  `SKEIND_UPDATE_URL`.
- `unpack.rs`: the safe unpack into `.update-staging/`.
- `guard.rs`: the pre-check, the update lock, the repair call and the layout check.
- `install.rs`: the renames, the rollback and the repair of an earlier crash.
- `probe.rs`: the one run of the staged binary.
- `messages.rs`: every line the command prints.
- `wait.rs`: the pure decisions after the stop (what a connect error or a probe means).
- `run.rs`: the order of work below.

The `update` arm lives in `cli/` beside `pair` and `devices`, with the same
`--identifier` / `--data-dir` fallback to `SKEIND_IDENTIFIER` /
`SKEIND_DATA_DIR`.

### The order

```mermaid
flowchart TD
    A["Connect to the running daemon"] -->|none| X1["Error: no daemon found"]
    A --> P["Check platform and key"]
    P -->|unsupported or no key| X7["Error"]
    P --> Q["Pre-check the directory, no lock"]
    Q -->|not a host package| X3["Error"]
    Q --> B["Lock the install directory"]
    B -->|held by another run| X2["Error: another update is running"]
    B --> C["Repair an interrupted run, check the layout"]
    C --> D["Pick the target version"]
    D -->|same version| X4["Say up to date, exit 0"]
    D -->|older, no --version| X3
    D --> E["Download, verify, unpack"]
    E -->|fails| X5["Error, nothing changed"]
    E --> F["Run staged skeind --version"]
    F -->|wrong output| X5
    F --> G["Swap the two directories, then the binary"]
    G --> H["Send the daemon stop, wait 60 s"]
    H -->|new version back| Y1["Running, exit 0"]
    H -->|other protocol answers| Y3["Installed, exit 0"]
    H -->|another version back| X6["Error naming both, exit 1"]
    H -->|nobody back| Y2["Installed, not running, exit 3"]
```

The diagram renders this section; the text is authoritative.

1. Connect to the daemon over the local socket. None running: the "no daemon
   found for identifier ... and data dir ..." error, and nothing else. A
   daemon with another protocol version gives "the running daemon and this
   skeind are different versions ...".
2. Check the host: Linux x86_64 or macOS arm64, and a build that carries the
   key. This happens before the install directory is touched or locked.
3. Find the install directory (the directory of the running binary) and check,
   without a lock, that it looks like a host package install or an interrupted
   one (`harness-config` or `harness-config.old`, and `units` or `units.old`).
   Otherwise the "this skeind was not installed from the host package; ..."
   error, and no file is created, so the copy bundled with the desktop app
   leaves no stray lock file even in a read-only directory.
4. Take an exclusive lock on `<install dir>/.update.lock`. A second concurrent
   `skeind update` fails with "another skeind update is running here". The
   lock file stays on disk.
5. Repair an interrupted earlier run (a missing directory with its `.old`
   beside it is renamed back), then check the layout: `harness-config` and
   `units` beside the binary.
6. Target: `--version X` (a leading `v` accepted), else the `version` in the
   newest release's `latest.json` (the app updater's manifest, which skips
   prereleases; capped at 1 MiB). The baseline is the installed binary, the
   one running the command, not the daemon. The same version without
   `--version` is "up to date"; when the daemon runs another build, the line
   gives both versions and tells you to restart the service. An older newest
   release is refused unless `--version` names it. An explicit `--version` may
   reinstall or downgrade.
7. Download `skeind-<version>-<os>-<arch>.tar.gz.sig`, then the archive, from
   the GitHub release into memory, capped at 16 KiB and 256 MiB. HTTPS only;
   env `SKEIND_UPDATE_URL` changes the base URL (https, or `http` on loopback
   only). Each request has a 30 s connect timeout and a 600 s overall
   timeout. Redirects: at most 10 hops, and a hop to plain http is refused
   unless it is loopback.
8. Verify the minisign signature against the embedded key. Legacy
   non-prehashed signatures are refused. The signed trusted comment must name
   this exact archive file and this exact version. A failure changes nothing
   on disk.
9. Unpack into `.update-staging/` inside the install directory (same
   filesystem), at most 512 MiB unpacked. Entries outside the package's top
   directory, `..`, absolute paths, symlinks and hard links are refused.
10. Run the staged binary once as `skeind --version` (10 s limit). Its output
    must contain the target version as a whole token.
11. `harness-config/` and `units/` are each swapped by two renames (old to
    `<name>.old`, new into place); then `skeind` is replaced by one rename,
    the last step and the commit point. A failure puts the directories back.
    When the rollback itself fails, the error ends with "the install may be
    inconsistent; run skeind update again".
12. Send `stop`, so the daemon exits and the service manager starts the new
    binary. Wait up to 60 s. The process running the command is the OLD
    binary, so after a protocol bump the new daemon refuses its hello. Four
    endings:
    - a daemon with a new instance id reports the target version: "skeind X
      is running", exit 0;
    - a daemon refuses the hello for its protocol version: "skeind X is
      installed and a daemon speaking another protocol version (protocol N)
      answers", exit 0. The refusal carries the protocol versions, not the
      build, so the build is not checked;
    - a daemon reports another version: an error naming both, exit 1;
    - nobody comes back: "skeind X is installed, but no daemon came back
      within 60 s; if no service manager runs skeind here, start it yourself",
      exit 3.
    "Went away" applies only when nothing listens at the stop: a line saying
    to start it, exit 0. Any other failure to reach the daemon for the stop,
    a protocol mismatch included, and a failed stop request are an error
    (exit 1) saying the new version is installed and that restarting the
    service finishes the update.

The installed unit (`~/.config/systemd/user/skeind.service`, the launchd
plist) is not touched, only the templates in `units/`.

### Decisions and why

- **The key is embedded at build time.** `build.rs` reads
  `plugins.updater.pubkey` in `app/src-tauri/tauri.conf.json`, so the app
  updater and the host share one source. A build can embed another key with
  env `SKEIN_BUILD_UPDATE_PUBKEY`. There is no run-time override: a key the
  attacker can set at run time would make the check worthless.
- **The version is bound through the trusted comment.** A valid signature
  alone would let an attacker, or a stale mirror, serve an older validly
  signed package in a newer one's place. The signed comment names the file
  and the version, and both must match.
- **The mirror variable is kept and documented (user decision).** Step 6
  means a mirror cannot install anything unsigned or renamed: only a
  signature by the embedded key passes. It can still choose which signed
  release is offered as newest, because `latest.json` is not signed. A
  downgrade is still refused without `--version`.
- **Nothing downloaded runs before verification.** The first execution
  (`skeind --version`) comes after step 5, and it catches a package for the
  wrong platform or version before anything is replaced.
- **The binary is renamed last.** It is never missing, and one rename is the
  commit point: before it the old binary is in place, after it the new one.
- **The directories are not atomic as a set; a rerun finishes (user
  decision).** Two directories cannot be swapped by one rename, and they swap
  before the binary. A crash between those steps leaves the OLD binary beside
  the NEW `harness-config` and `units`. The old daemon still starts, and until
  `skeind update` is run again a harness it starts reads the newer bundle. The
  rerun completes the update. A directory left missing with its `.old` beside
  it is renamed back by the repair (after the lock, before the layout check).
  There is no automatic rollback to the old directories.
- **HTTP client.** reqwest with `rustls-no-provider`, on the ring provider
  already in the tree, and the platform verifier for roots (the system CA
  bundle; `ca-certificates` on Linux). No aws-lc.
- **Exit 3 when no daemon comes back (user decision).** The new binary is
  installed, but a script must tell "installed, not running" from a failed
  update (1). A host started by hand always ends this way and must be
  started again. Exit 0 means a daemon at the target version answered.
- **The signed version comes from the release.** The signature's `version:`
  field is set by `tauri signer sign --app-version` in `release.yml`.

### What was verified

A live run on WSL Debian under a systemd user unit, with packages built by
`scripts/package-host.sh` and signed by tauri-cli 2.13.1
`signer sign --app-version` with a throwaway key:

- a tampered archive, a signature from another key and an older package
  served under the newer name were each refused, with the install untouched;
- a host one version behind was updated, restarted by systemd and answered
  again;
- a rerun said up to date;
- a downgrade was refused without `--version` and done with it;
- no daemon gave the no-daemon error;
- one request to the real github.com `latest.json` over HTTPS worked with
  the system trust roots;
- two updates started at once: one ran, the other was refused with "another
  skeind update is running here";
- an update to a build with `PROTO_VERSION` raised by one (built from a
  scratch copy) ended with the other-protocol success line and exit 0, and
  the new binary's `skeind devices` answered;
- a host started by hand was updated, its daemon stopped, nobody restarted
  it, and the command exited 3;
- a lone `skeind` outside a host package install was refused and no lock
  file was created.

### Not verified / limits

- No real release carries a host package yet, so no real package was
  downloaded from GitHub.
- macOS (launchd) was not run.
- The repair of an interrupted rename is covered by unit tests only
  (`guard.rs`, `install_tests.rs`), not by a live crash.
- Not built: updating from the client (parked), Windows hosts, automatic
  rollback of an interrupted update and a local-file install mode.

## Slice 20 as built (#995)

Slice 20 is the acceptance pass and the user documentation. No daemon or
app code changed.

What it delivered:

- [remote-mode-acceptance.md](remote-mode-acceptance.md): the #585
  acceptance lines checked live on 2026-12-20 against main at `1cd33bb`,
  with two real hosts (macOS over Tailscale, Debian under WSL2 over a
  local link), the keepalive and reconnect measurements, the host guide
  check and the findings.
- [remote-mode.md](remote-mode.md): the user guide (security model,
  pairing, host states, devices, versions, known limits).
- A "Remote mode" section in `docs/backlog.md` for the ideas left out on
  purpose (echo prediction, compression, Windows host, upload, update
  from the client).
- The explainer `explainers/skeind-remote-mode.html` now describes remote
  mode as built.
- The release-notes rule: a release that changes `PROTO_VERSION` must say
  that paired hosts need `skeind update` (also in the release-workflow
  skill).

Keepalive and reconnect outcome:

- On a direct Tailscale link the host's 60 s drop of a silent client, the
  1, 2, 5, 10 s then 30 s retry gaps and the 10 s connect timeout were
  measured as coded. An idle connection stayed up for 7 minutes, but the
  20 s ping cadence and the client's own 60 s rule were not isolated (the
  client noticed the loss after 31 s, most likely through a failed send).
  No value was changed.
- No jitter is implemented; on 2026-12-20 it was decided to keep it that
  way and correct the plan text, because a host has one or two desktop
  clients.
- A relayed path, packet loss and a silently dropping path were not
  measured.

Follow-up issues filed from the pass: #1026, #1027, #1028, #1029, #1030.

See [remote-mode.md](remote-mode.md) for the guide and
[remote-mode-acceptance.md](remote-mode-acceptance.md) for the evidence.

## Child issues

One per slice, filed on 2026-12-17 as children of #585:

- #976 skeind P3: persistent daemon id in the hello (PROTO_VERSION 13).
- #977 skeind P3: device store and pairing, daemon side.
- #978 skeind P3: network listener, TLS and device-token upgrade.
- #979 skeind P3: pairing over the network and live revocation.
- #980 skeind P3: skein-client remote endpoint with pinned TLS.
- #981 skeind P3: workspace root and `workspaces` requests.
- #982 skeind P3: remote path rules and traversal tests.
- #983 skeind P3: phase inputs from several clients.
- #984 skeind P3: login-shell capture for a service-started daemon.
- #985 skeind P3: app daemon set, N links in Rust.
- #986 skeind P3: frontend keys by `(daemonId, id)`.
- #987 skeind P3: hosts, pairing UI and keychain.
- #988 skeind P3: remote rooms in the strip and the devices UI.
- #989 skeind P3: host connection states and offline rooms.
- #990 skeind P3: host picker and daemon-side folder browser.
- #991 skeind P3: remote gating of client-local path features.
- #992 skeind P3: design preview tunnel (paged `design.fetch`).
- #993 skeind P3: standalone host package and service start.
- #994 skeind P3: `skeind update` with signature check and manual fallback.
- #995 skeind P3: acceptance pass and docs.
