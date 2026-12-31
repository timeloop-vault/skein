# skeind P3b: daemon-to-daemon link (#586)

Status: design, decided by Stefan on 2026-12-23 (D1 to D9 below). Details
not asked are in "Proposed decisions not put to the user". Built so far:
slices 1 (wire types), 2 (the peer credential and the accepting side), 3
(the peer store and the dialer), 4 (the app's switch and link state), 5
(routed mail), 6 (expiry, delivery notices, history and caps) and 7 (merged
listings). Agents on two linked daemons can mail each other and list each
other's rooms. `createRoom`, `closeRoom`, `openHarness` and `closeHarness`
still answer `not_implemented`. See the "Slice N as built" sections, 1 (#1107)
to 7 (#1113).

Epic: #575. Issue: #586. Design: [skeind-design.md](skeind-design.md)
("Cross-daemon routing"). P3: [skeind-p3-design.md](skeind-p3-design.md).
User doc: [remote-mode.md](remote-mode.md). Agent API:
[agent-api.md](agent-api.md). Sibling design, written in parallel and
possibly not there yet: `docs/skeind-p4-design.md` (#587, approvals).

P3b adds a link between two daemons. An agent in a room on one machine can
send mail to a room on another, list that machine's rooms, and, with the
user's consent, open and close rooms there. A harness still talks only to
its own daemon. That daemon routes.

## Goals and non-goals

Goals:

- Mail between rooms on two linked daemons. Mail to an offline daemon
  waits and arrives once.
- Listings that include linked daemons and say which answers are live.
- `create_room`, `close_room`, `open_harness` and `close_harness` across
  the link, only where the owner has switched them on.
- The owning daemon checks every rule for its own rooms.
- A link credential that can do far less than a device token.

Non-goals:

- Terminal bytes, review or the event stream over the link. Clients connect
  to each daemon directly.
- Sign-off or approvals over the link.
- Relaying through the client.
- Links between two hosts (D6).
- Discovery UX.
- Per-request approval of rooms by a person (D2).

## What #585 already delivers

As found when the design was written; the slices below change it.

| #586 requirement | Status | Evidence |
| --- | --- | --- |
| A persistent daemon id | Met | `crates/skein-daemon/src/daemon_id.rs:20-36`; sent in the hello reply, `crates/skein-proto/src/wire/hello.rs:50-59` |
| Daemon-qualified room ids | Partly | Qualified keys exist in the webview (`app/src/daemonKeys.ts:44-46`) and in room links (`?daemon=`, `crates/skein-daemon/src/agent_api/links.rs:28-44`). The agent API holds the daemon id for links (`agent_api/state.rs:127`, set at `daemon.rs:501`) |
| A transport with TLS, a bearer token and a pinned key | Met, needs a dependency change | `crates/skein-client/src/remote.rs:40-72`, `crates/skein-client/src/tls.rs:123-138`. `skein-client` does not depend on `skein-daemon` (`crates/skein-client/Cargo.toml`), so the daemon can use it. Today it is only a dev-dependency (`crates/skein-daemon/Cargo.toml:73-78`) |
| A credential scoped to routed verbs | Partly | Device tokens, pairing, revoke and expiry exist (`crates/skein-daemon/src/devices/mod.rs:190-243`, `:281-288`), revoke and expiry close live connections (`devices/mod.rs:281-288`, `:309-311`, `devices/connections.rs:64-90`), with a cap of 8 per device and a 5 s sweep (`transport/net/mod.rs:106-107`). The `devices` table has no kind, scope or role column (`db/schema.rs:444-452`) |
| Gating by who is connected | Partly | Origin is `Local` or `Remote` (`dispatch/context.rs:9-16`). Only `Remote` is gated, by claimed paths and ids, not by request group (`dispatch/mod.rs:288-293`, `dispatch/remote_scope/gate.rs:30-64`) |
| Daemon-to-client calls (for the reverse direction) | Met as a channel | `crates/skein-proto/src/wire/client_call.rs:37-62`. The app refuses all of them from a remote daemon (`app/src-tauri/src/daemon_conn/remote.rs:135-146`). #1021 is the open decision about that; this design does not affect it |
| One daemon dials another | Not met | Every `skein_client` use in `crates/skein-daemon/src` is under `transport/tests/`, `transport/net/tests/` or `transport/tests.rs` |
| `createdBy` names a room on a daemon | Not met | `CreatedBy` holds bare `room_id` and `harness_id` (`crates/skein-proto/src/rooms.rs:312-331`), stamped at `agent_api/verbs/room_create.rs:343-350` |
| Store-and-forward mail with dedupe and expiry | Not met | One mail table per daemon, no outbox, no dedupe, no expiry (see "Today") |

## Today

**Mail.**

- One table, `harness_messages` (`db/schema.rs:414-423`): id, recipient
  room and harness, sender room and harness (nullable), body,
  `created_ms`, `read_ms`.
- `send_message` is in `agent_api/verbs/mail.rs:263-339`. `to` is resolved
  at send time (`verbs/mail_routing.rs:14-55`). A room id means the first
  harness that can read mail (`verbs/mail_routing.rs:108-115`).
- The id is a new UUID (`verbs/mail.rs:319`). Nothing dedupes it.
- A body is at most 64 KiB (`verbs/shared.rs:8`). A sending room may send
  30 per 60 s (`verbs/mail.rs:16-17`, `db/mail.rs:255-268`). A recipient
  holds at most 100 unread (`verbs/mail.rs:22`).
- Inbox order is `created_ms`, then `rowid` (`db/mail.rs:76`, `db/mail.rs:99`).
- `read_messages` is at `verbs/mail.rs:343-408`, `message_history` from
  `verbs/mail.rs:490`.
- Storing a message calls the mail hook (`agent_api/state.rs:388-401`),
  bound to the delivery worker at `daemon.rs:420-427`.
- Rows are deleted only by `sweep_orphans`, when the recipient room record
  is gone (`db/sweep.rs:25`, `db/sweep.rs:55-70`).
- `latest_status_by_room` reads the newest `status:` body per sending room
  (`db/mail.rs:299-318`).

**create_room** (`agent_api/verbs/room_create.rs:143`).

- The Rooms tool group switch is checked at `:234`.
- At most 5 attempts per 60 s per calling room (`:32-33`).
- At most 20 open agent-created rooms per repository group (`:47`,
  counted at `:256-281`). The count includes every open room with
  `created_by` set, whoever created it.
- There is no user confirmation in the daemon
  (`agent_api/verbs/room_create.rs:143-360` asks for none), and the tool
  wording does not ask for one (`agent_api/mcp/instructions.rs:31-45`,
  `mcp/specs.rs:216-240`,
  `app/src-tauri/harness-config/claude-plugin/skills/skein-mail/SKILL.md:47`).

**close_room** (`agent_api/verbs/room_close.rs:84`).

- Self and creator checks compare the bare room id (`:123`, `:131-135`).
- The sign-off check (`:151-175`) uses `verbs/review.rs:511` and
  `review_surface/signoff.rs:86`, which compares the stored `head_sha`
  with the room's HEAD.
- Unsaved Files buffers are asked about with `files.dirty`
  (`verbs/close_apply.rs:24-25`, `:50-61`).

**open_harness and close_harness** (`agent_api/verbs/harness_control.rs`).

- The scope is the caller's own room or one it created (`:173-186`,
  `:408-421`).
- One shared bucket of 10 per 60 s (`:34-35`). At most 8 harnesses per
  room (`:41`).

**Listings.** `list_rooms` (`verbs/list_rooms.rs:226`, `created_by: "me"`
at `:233-264`), `get_room` (`verbs/room_listing.rs:207`), `list_harnesses`
(`verbs/room_listing.rs:312`), and `find_rooms_for_path`
(`verbs/find_rooms.rs:92`), where `safe_to_remove` is `archived || retired`
(`:124`).

**Auth.** A bearer token names one room (`agent_api/auth.rs:124-151`). Some
tool names are refused by name (`agent_api/mcp.rs:86-122`).

## Decisions

### D1. Link setup: a switch per host

Decided by Stefan, 2026-12-23.

**Decision.** Settings > Hosts has a "Link daemons" switch per host, off by
default. Turning it on does two steps. First, the app, over its existing
device connection, asks host B for a separate peer credential
(`peers.mint`). Second, it hands address, port, key hash and token to the
local daemon A (`peers.link`, local socket only). A keeps them in an
owner-only file `<data_dir>/peers/<daemonId>.json`, protected like the TLS
key (`tls_identity/mod.rs:39`, `:274`, `:295`, `:301`). Never in
`hosts.json` (`app/src-tauri/src/hosts/store.rs:1`) or the app keychain.

**Reason.** The user needs no second code. This bends "pair on the host
only" (P3 D11; `openPairing` is refused for a non-local origin,
`dispatch/devices.rs:26-28`). It is acceptable only because a peer
credential can do strictly less than the device token the app already
holds, which is a full login (P3 D1).

**Rejected.**

- A second code typed from the host (`skeind pair --peer`).
- An automatic link for every paired host.

**Consequences.**

- A new request `peers.mint` that a device origin may call.
- The daemon stores a secret in a file. A headless daemon has no keychain.
- Revoking the minting device revokes the peer credential too (D7).

### D2. Peer rights: mail on, rooms opt-in

Decided by Stefan, 2026-12-23.

**Decision.** A link allows mail and read-only listings in both
directions. `create_room`, `close_room`, `open_harness` and `close_harness`
from the other side need a second switch on the owning daemon, per peer:
"This host may open rooms here". It is off by default and set separately on
each daemon. A person sets it through a client or on the host
(`skeind peers rooms`). A request that arrives over the link cannot set it.
Where it is stored and when it resets is in "Link and credential".

**Reason.** Opening a room with a prompt runs an agent. The switch is the
daemon-enforced form of the user's yes for cross-daemon rooms: standing
consent.

**Rejected.**

- Everything allowed once linked.
- Per-request approval by a person. It depends on #587 and stalls
  unattended work.

**Consequences.**

- A new setting per peer, and a `peer_rooms_disabled` refusal.
- With the switch on, the peer can run code on this daemon (see "Threat
  model").

### D3. Ids: bare is local, no rewrite

Decided by Stefan, 2026-12-23.

**Decision.** A bare id means "on my own daemon". A room or harness
elsewhere is `<daemonId>/<id>`, the webview's form
(`app/src/daemonKeys.ts:11`, `:22-34`). Stored records are not rewritten.
`CreatedBy`, `HarnessCreatedBy` (`crates/skein-proto/src/rooms.rs:195-201`)
and `ClosedBy` (`rooms.rs:339-345`) gain an optional `daemonId`; absent
means this daemon. So does `ClosedByRef`, the archive command's attribution
(`crates/skein-proto/src/room_commands.rs`). This follows the field policy:
every new Room or Harness field is `#[serde(default)]` or `Option`.

**Reason.** Existing data stays valid and agents keep the ids they know.

**Rejected.**

- Always-qualified output.
- Rewriting stored ids.

**Consequences.**

- Every creator or scope check compares the pair (daemon, room).
- #586 asks how existing ids migrate. They do not.

### D4. Queued mail: expire and tell the sender

Decided by Stefan, 2026-12-23.

**Decision.** Queued mail expires 7 days after it was sent. On expiry or a
final refusal the sending harness gets a short notice in its own inbox.
`send_message` answers `queued` or `delivered`. `message_history` shows the
state.

**Reason.** A sender must learn that a message will not arrive.

**Rejected.**

- State only, with no notice.
- Never expiring.

**Consequences.** An outbox table, an expiry sweep and a notice row. One
exception: when the delivery attempt made inside `send_message` gets a final
refusal, the sender gets it as the tool's error and no notice, because it
was already told. Notices are for mail that had been answered `queued`.

### D5. find_rooms_for_path: own daemon unless asked

Decided by Stefan, 2026-12-23.

**Decision.** By default the answer covers the caller's own daemon, as
today. An optional `daemon` argument asks one linked peer about a path on
that peer's disk. If the peer is offline the answer says so and never
reports `safe_to_remove: true`.

**Reason.** A path belongs to one machine's disk. Merging would let an open
room on another machine with the same path text block an unrelated local
cleanup. This departs from #586's "merge" wording on purpose.

**Rejected.** Merging all peers.

**Consequences.** The worktree sweep keeps today's behaviour.

### D6. No host-to-host links

> **Replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O13, #1204), not built yet: a daemon may dial
> any daemon that accepts connections and gave it a link credential; no
> relaying.
> The text below is kept as history and still describes the code.

Decided by Stefan, 2026-12-23.

**Decision.** Links exist only between a daemon that dials (the desktop's)
and each host it paired. A room on host B cannot reach host C. Mail to an
unlinked daemon is refused at once (`unknown_daemon`). Parked.

**Reason.** The rule that a remote daemon never dials a laptop leaves two
hosts with no link unless one is added.

**Rejected.**

- The desktop daemon relaying. It fails when the desktop is off and adds
  two-hop trust.
- Hosts dialing each other. A larger design.

**Consequences.** A peer's answer to a listing covers only its own rooms.
It never includes its own peers' rooms.

### D7. Revoking a device revokes the peer credentials it minted

Decided by Stefan, 2026-12-23.

**Decision.** The host records which device minted each peer credential.
Revoking that device, or its expiry, also revokes those credentials and
closes their links.

**Reason.** One action cuts off a lost machine.

**Rejected.** Independent credentials: two revokes, easy to forget.

**Consequences.** Re-pairing the app drops the link, and it must be switched
on again. The app unlinks on a re-pair, because a re-pair today leaves the
old device valid on the host (`app/src-tauri/src/hosts/service.rs:225-315`
revokes nothing). A credential minted over the local socket on the host has
no minting device and is revoked by name (`skeind peers revoke`).

### D8. Disabling a host pauses its link

Decided by Stefan, 2026-12-23.

**Decision.** Disabling a host in Settings > Hosts also stops the daemon's
link. The app sends `peers.setEnabled {daemonId, enabled}` to the local
daemon (local socket only). While disabled the daemon does not dial, mail
both ways waits in the outboxes and expires as usual, and room verbs answer
`daemon_offline`. Enabling resumes.

**Reason.** A host the user switched off should not stay connected.

**Rejected.** The link keeps running while the host is hidden.

**Consequences.** A paused link is a link state. The app sends the current
value again whenever it connects to the local daemon, so the two cannot
drift.

### D9. A peer may name any folder, like a local agent

Decided by Stefan, 2026-12-23.

**Decision.** With the rooms switch on, a peer's `createRoom` has no extra
path rule. It may name any folder the owning daemon's own agents could.
`create_room`'s existing checks apply: absolute, a directory, and a git
repository in worktree mode (`agent_api/verbs/room_create.rs:204-232`). This
holds on a daemon with a workspace root too: the agent API has no
workspace-root rule for local agents today, and a peer gets the same.

**Reason.** Once the switch is on, the peer can run an agent as the daemon
user. A path rule would promise more than it delivers (the argument of P3
D1). The simplest rule is the same as local.

**Rejected.**

- Known repositories only: under the workspace root, else a repository the
  daemon already has a room for.
- Known repositories with no new worktrees.

**Consequences.** A compromised host with the switch on can start an agent in
any git repository on the other machine, and in `current` branch mode in any
folder, not only ones already used through Skein (see "Threat model").

## Link and credential

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant App as Desktop app
    participant B as Host B daemon
    participant A as Local daemon A
    U->>App: switch "Link daemons" on
    App->>B: peers.mint over the device connection
    B-->>App: peer token
    App->>A: peers.link over the local socket
    A->>B: TLS with pinned key, bearer peer token
    A->>B: hello as client kind Daemon with daemonId
    Note over B: kind and capabilities come from the credential
    B-->>A: hello reply with daemonId
    Note over A,B: link live
```

*Figure 1: turning the switch on gives A a credential for B, and A then
dials B.*

1. The user turns the switch on for host B.
2. The app asks B to mint a peer credential.
3. B returns the token, once, and the credential id. The app stores the id,
   which is not a secret, as `peerCredentialId` in the host's entry in
   `hosts.json`. It is one of two new optional fields beside the first seven (the other is
   `pendingRevoke`, see "Slice 4 as built (#1110)")
   (`app/src-tauri/src/hosts/model.rs:8-22`).
4. The app passes address, port, key hash and token to A.
5. A connects to B with the pinned key and the peer token.
6. A says hello with its own daemon id. B takes the connection's kind and
   capabilities from the credential, not from the hello.
7. B answers with its daemon id, which A checks.

Renders: "Link and credential". Non-normative: the text is authoritative.

**Credential.** A separate `peer_credentials` table: `id`, `name`,
`token_hash`, `peer_daemon_id`, `minted_by_device_id` (nullable),
`rooms_allowed`, `created_ms`, `changed_ms`, `last_used_ms`, `revoked_ms`.
It is left out of the db snapshots like `devices`
(`db/snapshots.rs:41-49`). It is not a `kind` column on `devices`: an older
skeind after a manual downgrade would ignore such a column and accept a peer
token as a full device login, because it looks a token up in that table by
hash and reads only the columns it knows (`db/devices.rs:75`,
`devices/mod.rs:247-264`). The `/ws` upgrade
(`transport/net/upgrade.rs:97`) checks both tables.

- A peer credential has no expiry of its own. It follows its minting device
  (D7): revoking the device, or its expiry (found by the 5 s sweep,
  `transport/net/mod.rs:107`), sets `revoked_ms` on its credentials and
  closes their connections. The upgrade also refuses a credential whose
  minting device is revoked or expired.
- A new mint for the same peer daemon id revokes the earlier credential.
- One live connection per peer credential: a newer one replaces the older.
  (Devices instead refuse past a cap, `devices/connections.rs:74-77`.)

**The rooms switch (D2).** On the accepting daemon it is `rooms_allowed` on
the credential row. On the dialing daemon it is a field in the peer file.
Each direction of a connection is checked against its own field. A new
credential or peer file starts with it off, and it is never inherited by
daemon id. Unlink turns A's side off at once; B's row keeps its value until
B's credential is revoked (see "Unlink").

**Origin and allowlist.** A new origin
`ConnectionOrigin::Peer { peer_daemon_id, credential_id }`. Two layers
enforce it, because the dispatcher does not see every frame: the connection
read loop handles `Subscribe` itself
(`transport/connection.rs:189-197`) and opens streams before it dispatches
(`:280-289`).

- The connection layer refuses every frame on a `Peer` connection except
  `Request` and `RequestNow` carrying a `peer` group request, and replies to
  client calls. `Subscribe` and any request that opens a stream are refused
  `peer_scope`.
- The dispatcher applies an allowlist, the opposite of the `Remote` gate
  (`dispatch/mod.rs:291-293`). Only the new request group `peer` is
  accepted. Everything else is refused `peer_scope` before any handler,
  through an exhaustive match, so a new request group is refused by default.

The `peer` group is refused `peer_only` for `Local` and `Remote` origins. So
the caller's daemon id always comes from an authenticated credential.

**Hello.** A new `ClientKind::Daemon` (today `App`, `Tray`, `Cli`,
`wire/hello.rs:8-12`). `Hello` gains an optional `daemonId`. B refuses a
peer connection whose hello `daemonId` differs from the credential's
`peer_daemon_id`, with the code `wrong_daemon`. A refused hello says why in
`HelloReply::Refused`'s optional `code`: absent means version mismatch, else
`self_link`, `wrong_daemon` or `peer_scope` (a false kind or capability).
The dialer can then stop retrying. Today the daemon registers the hello's `clientKind` and
capabilities as sent (`transport/connection.rs:135-141`, `:385-388`,
`client_router/peers.rs:206-226`). For a `Peer` origin it instead registers
kind `Daemon` and capabilities exactly `{Peer}`, and refuses a hello that
claims anything else. A `Local` or `Remote` origin can never register
`Peer` or kind `Daemon`. The router entry also records the peer's daemon id,
so a call can target one peer (today an entry has no id of that kind,
`client_router/peers.rs:60-66`).

A refuses a reply whose `daemonId` is not the one it linked, the app's
existing `wrongDaemon` rule
(`app/src-tauri/src/daemon_conn/supervisor.rs:455-456`,
`app/src-tauri/src/daemon_conn/remote.rs:115-119`). The exact
`PROTO_VERSION` match applies
(`crates/skein-client/src/connect.rs:117-130`). On mismatch the link state
is `incompatible`, mail queues and verbs fail.

**Own daemon id.** `peers.mint`, `peers.link` and a peer hello that name the
receiving daemon's own id are refused `self_link`. Without this, a cloned
data folder or a crafted mint could make foreign mail and `createdBy` read
as local, because an own-id-qualified id is treated as local.

**Peer label.** Each side has one locally stored label for a peer. The hello
has no host name, so on B it is the `name` given to `peers.mint`: the user's
client sets it at mint time, B sanitises it then and stores it on the
credential row. On A it is the `label` given to `peers.link`, which is the
host's name in the app's host list. The label is what a daemon uses in
`daemon.hostName` and in the `daemons` entries of listings, always
marked as remote. It is not peer-supplied text at delivery time: nothing the
peer sends over the link can change it. But the peer's machine may have chosen
it when it was stored, so it never goes into text that is pasted into a harness
(see "Nudge text"). A does not use the `hostName` of B's
hello reply for this.

**Request group `peers`** (managing links):

| Request | Who may call it | Effect |
| --- | --- | --- |
| `mint {peerDaemonId, name}` | `Local`, `Remote` | Creates a peer credential, stores the sanitised name, records the minting device. Returns token and credential id |
| `link {daemonId, address, port, keyHash, token, label}` | `Local` only | Writes the peer file and starts dialing |
| `unlink {daemonId}` | `Local` only | Deletes the file, closes the link; queued mail for that peer fails if the peer is then not linked either way (slice 6) |
| `setEnabled {daemonId, enabled}` | `Local` only | Pauses or resumes a dialed link (D8) |
| `list` | `Local`, `Remote` | Links dialed and credentials accepted, each with a state (connecting, live, offline, paused, incompatible, refused with a reason), its rooms switch and when it last changed |
| `setRooms {daemonId, allowed}` | `Local`, `Remote` | The D2 switch for that peer |
| `revoke {daemonId, credentialId?}` | `Local`, `Remote` | Revokes the peer's credential (only that one when `credentialId` is given) and closes its link |

All of `peers` is refused for a `Peer` origin. `daemonId` must parse as a
UUID, because `link` turns it into a file name.

`devices.revoke` acts on device rows only (`dispatch/devices.rs:65-69`), so
a peer credential has its own `revoke`.

A daemon counts a peer as linked if it dials it (a peer file) or has an
active peer credential for it. `list` also returns inactive credentials, as
`refused`; they are not links.

**Notice of changes.** Which of these changes the app shows is listed under
"Slice 4 as built (#1110)". Every link, unlink and rooms switch change emits an
event that the app shows as a notice. It is one typed event,
`skein://peers-changed`, with `PeersChanged {daemonId, label, change, state?,
reason?}`. `change` is one of `linked`, `unlinked`, `paused`, `resumed`,
`roomsOn`, `roomsOff`, `minted`, `revoked` or `state`. The payload has no
top-level `daemon` or `seq`: the app and the event sink write those.

**On the host.** `skeind peers` lists accepted peers, their link state and
rooms switch. `skeind peers rooms <daemonId> on|off` sets the switch.
`skeind peers revoke <daemonId>` revokes. All three are clients of the local
socket, like `skeind devices` (`crates/skeind/src/cli/`).

**The dialer.** A `peer_link` supervisor in `skein-daemon`, one task per
linked peer, dialing with `skein-client` (which becomes a normal
dependency). Backoff 1, 2, 5, 10, 30 s with `Retry-After` as the floor, the
app's numbers (`app/src-tauri/src/daemon_conn/mod.rs:133`,
`app/src-tauri/src/daemon_conn/remote.rs:159-166`). Revoked, expired,
unauthorized, key mismatch and wrong daemon are terminal until the user
links again (the full list is under "Slice 3 as built"). It runs with no app
attached. The desktop daemon needs no `--listen`. `skein-client` reports a
`HelloReply::Refused` that has a `code` as its own error, not as a version
mismatch.

**Unlink.** A deletes its peer file and closes the link. If B is then not
linked in either direction, A fails its queued mail for B, with a notice for
each message. The app then revokes the credential on B
with `peers.revoke {daemonId, credentialId}` over its own device
connection, with the `peerCredentialId` it stored at link time. The app does
this and not A, because a `Peer` origin may not call `peers`. If B is
unreachable, the app keeps a pending revoke (daemon id and that credential
id, no token) in its host list and sends it when the host next connects.
Naming the credential id means a late pending revoke cannot kill a newer
link. Until the pending revoke lands, or `skeind peers revoke` is run on B,
B's credential row stays valid and keeps its rooms switch. Removing a host
unlinks first.

Residual: if the host is removed while unreachable, the app deletes its
token (`app/src-tauri/src/hosts/service.rs:364-377`) and cannot send the
revoke. The credential stays valid on B until someone runs
`skeind peers revoke <daemonId>` there, or revokes the minting device (D7).

**Revoked by B.** When B revokes A's credential (by `peers.revoke` or D7),
B fails its own queued mail for A with notices, unless B also dials A. A's link goes to the
terminal state `refused` (revoked). A's queued mail for B waits and expires
with notices as usual, unless the user links again.

## Direction

> **Replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O13, #1204), not built yet: a daemon may both
> dial and be dialled.
> The text below is kept as history and still describes the code.

A dials B. B never dials. Both directions of traffic ride that one
connection.

- A to B: requests in the `peer` group.
- B to A: the existing daemon-to-client call channel (`ClientCall`,
  `wire/client_call.rs:37-62`, served by `client_router/`) gains a
  `Peer { request }` variant. It is gated by a new capability `Peer` that
  only a `Daemon` client advertises. A answers it with the same
  `PeerRequest` handler.

A call to B's peer goes to that peer's connection, not to any client with
the capability. The in-process client never counts as having `Peer` (today
it counts as having every capability, `client_router/mod.rs:73-78`). A
authenticates B by the pinned TLS key plus the hello `daemonId`. B
authenticates A by the peer token.

On the dialing side, `peer_link` answers only `ClientCall::Peer`. It refuses
`Agent` and `Capture` calls from B itself (`wire/client_call.rs:37-50`).
They never reach A's client router or the app.

| State | Mail | Room verbs | Listings |
| --- | --- | --- | --- |
| A up, B up | Delivered both ways | Work both ways, where switched on | Live |
| A up, B down | A's mail to B waits on A | A's verbs toward B fail `daemon_offline` | A shows B's cache, stale |
| A down, B up | B's mail to A waits on B | B's verbs toward A fail `daemon_offline` | B shows A's cache, stale |

When the desktop is off nothing reaches A. B's mail to A waits in B's
outbox (7 day expiry, D4) and drains when A next dials. A paused link (D8)
behaves the same way in both directions.

## The PeerRequest set

`PeerRequest` lives in `skein-proto` (`peer.rs`). This is the complete list.
Anything else does not exist on the link.

`mailDeliver`, `listRooms`, `getRoom`, `listHarnesses`, `findRoomsForPath`,
`createRoom`, `closeRoom`, `openHarness`, `closeHarness`.

There is no sign-off, no review verb, no design verb, no approval or
permission answer, no settings, no files and no terminal. `listRooms`,
`getRoom`, `listHarnesses` and `findRoomsForPath` answer only about the
receiving daemon's own rooms.

**Peer-facing replies.** Every `PeerRequest` answers with its own set of
reply types, not the local ones. They carry the local reply's fields minus
links (`url`; the receiver builds links from ids) and minus the next three.
No reply carries `signoff`, `session_id`
or `last_status`, in `getRoom`, `listRooms`, `listHarnesses` and
`createRoom` alike. Today's replies carry them
(`verbs/room_listing.rs:160`, `:194`, `verbs/list_rooms.rs:91`,
`verbs/room_create.rs:390`). Each reply has a test.

**Refusals to a peer are coarsened.** A forwarded `close_room` answers one
code, `not_signed_off`, for never approved and for stale (today two,
`verbs/room_close.rs:157-173`). `unsaved_files` carries no file names (today
it does, `verbs/close_apply.rs:82-85`).

What still leaks: one bit of sign-off, that unsaved buffers exist, and
`permission_open` or phase `permission` in listings and harness refusals.

## Caller identity

Every `PeerRequest` that acts for a room carries `{roomId, harnessId?,
roomName?, harnessName?}` of the calling room, with bare ids. The names are
display text, cleaned before they are stored (see "Peer text"), and never
used in a check. The receiving daemon always takes the daemon
part from the authenticated link, never from the payload. So a peer can
speak for any of its own rooms (which one cannot be verified), but never for
a room of the receiving daemon or of a third daemon.

The verbs take a `Caller` that must today be a local room
(`verbs/room_create.rs:197-202`, `verbs/harness_control.rs:160-165`).
`Caller` becomes either local `{room, harness}` or peer
`{daemon, room, harness}`. The "caller room must exist" check and the `self`
rules (`close_room`, `verbs/room_close.rs:123`, and the self-harness branch of
`close_harness`, `verbs/harness_control.rs:422-436`) apply to local callers
only.

## Ids for agents

**Input.** Any `to`, `room` or `harness` argument accepts a bare id or
`<daemonId>/<id>`, split at the first `/`. The own daemon id qualified is
treated as local. An unknown daemon id is refused `unknown_daemon`.
`create_room` has no id to qualify, so it gains an optional `daemon`
argument. With a foreign `daemon`, `path` is required: the default is the
calling room's folder (`verbs/room_create.rs:201-212`), which is on the
wrong disk.

**Output.** Local ids stay bare. Foreign ids are qualified, and each foreign
room carries `daemon: {id, hostName}`, where `hostName` is the peer label.

**What a peer may send.** Ids from a peer must have the local form. A room id
is `s` and 1 to 5 characters of `0-9a-z`; a harness id is `h` and the same
(`agent_api/verbs/harness_build.rs:165-188` mints five;
`app/src/harnessCreation.ts:9` can yield fewer). A message id and a daemon id
are UUIDs. Anything else is refused `invalid_id`, so a room or harness with a
hand-made id cannot take part over a link.

**Peer text.** Every peer-supplied string that is stored or shown (room and
harness names, failure reasons, resolved names), and the `mint` and `link`
labels when they are stored, is made one line, length capped (names 64
characters, reasons 200), with control and bidirectional characters stripped.
The character set is the devices name rule's (`devices/mod.rs:119-136`; that
rule refuses, this one strips).

**Nudge text.** The mail nudge is pasted and submitted into a waiting
harness, and it names sender rooms (`prompt_delivery/mail.rs:364`,
`prompt_delivery/mail_nudge.rs:92-99`; the names come from
`unread_mail` in `agent_api/verbs/mail.rs`, which falls back to the raw room id). For
mail from a peer the nudge holds no peer-supplied string and no peer label: only
"another machine" and a count (decided by Stefan, 2026-12-27; the first design
had the label in it). The label is no safe text here: on the dialing side the
app takes it from the host's own answer when pairing, and on the accepting side
the other machine's app names it at `peers.mint`.

**Checks.** The owner compares the pair (daemon, room) everywhere it
compares a room id today. A local caller matches only `createdBy` with no
`daemonId`. A peer caller matches only `createdBy.daemonId` equal to that
peer. This covers the "own room" tests too: the `self` refusal
(`verbs/room_close.rs:123`) and the `target.id == caller.room_id` half of
the harness scope (`verbs/harness_control.rs:173`, `:408`) apply only to
local callers. A test must prove that a peer's room id equal to a local room
id never matches.

If a peer's daemon id changes (reinstall), it can no longer close rooms it
created. The user closes them. `created_by: "me"` works across daemons by
the same pair.

**Stored mail.** `harness_messages` gains nullable `from_daemon_id`,
`sent_ms`, `from_room_name`, `from_harness_name`, `notice` and
`about_message_id`. The codebase adds a column to an existing table with an
`ADD COLUMN` guarded by a `PRAGMA table_info` check, because
`CREATE TABLE IF NOT EXISTS` will not change an existing one
(`db/schema.rs`).

A peer room id can equal a local room id. So every query or check keyed on
`from_room_id` or on a caller room id compares the pair (daemon, room), a
local room having no daemon:

- the rate count (`db/mail.rs`, `db/mail_caps.rs`);
- `latest_status_by_room` (`db/mail.rs`), grouped by the pair, so a peer's
  entry is keyed by the qualified id;
- `latest_message_from_room` (`db/mail.rs`), used for `list_rooms`
  `last_status` (`verbs/list_rooms.rs`);
- `is_outbound` in `message_history` (`verbs/mail_history.rs`) and the
  history SQL (`db/mail_history.rs`);
- `queue_first_prompt` (`verbs/room_create.rs`), which for a peer's
  `createRoom` stores the qualified sender;
- sender names in `read_messages` (`verbs/mail.rs`) and the app's
  unread and status summaries.

Listings served to a peer omit `last_status`.

**Paging.** `message_history` over inbox plus outbox is one merged order by
`created_ms`, then id (`db/mail_history.rs`). `since` accepts an id from either table and returns the
rows strictly after it in that order.

## Store-and-forward mail

```mermaid
sequenceDiagram
    autonumber
    participant S as Sending harness
    participant A as Daemon A
    participant B as Daemon B
    S->>A: send_message to a room on B
    A->>A: write outbox row
    A-->>S: queued
    Note over A,B: B is offline
    A->>B: B is back, A dials and sends mailDeliver
    B->>B: insert with the sender's id and nudge
    B--xA: reply lost
    A->>B: mailDeliver again with the same id
    B-->>A: delivered, nothing inserted
    A->>A: mark delivered
    opt not deliverable within 7 days
        A->>A: mark expired
        A->>S: undeliverable notice in the inbox
    end
```

*Figure 2: mail waits in A's outbox while B is offline, a repeat send is
deduped, and undeliverable mail becomes a notice.*

1. A harness sends to a room on B.
2. A writes an outbox row.
3. A answers `queued`.
4. When B is back, A sends `mailDeliver`.
5. B inserts the row and fires the nudge.
6. The reply is lost.
7. A sends the same message again.
8. B answers `delivered` and inserts nothing.
9. A marks the row delivered.
10. Instead, if it was never delivered within 7 days, A marks it expired.
11. A puts a notice in the sender's inbox.

Renders: "Store-and-forward mail". Non-normative: the text is
authoritative. The figure shows A sending; B sends to A the same way, over
`ClientCall`.

**Sender side.** For a foreign `to`, `send_message` checks in order: mail
group on, body limits, peer linked (else `unknown_daemon`, nothing queued),
the sender's rate cap (counting outbox rows too), outbox caps. It mints the
UUID, writes a row to a new `mail_outbox` table and returns
`{messageId, state}`. The row holds: id, `to_daemon_id`, `to` as given,
`from_room_id`, `from_harness_id`, name snapshots, body, `created_ms`,
`expires_ms`, state (`queued`, `delivered`, `failed`, `expired`),
`attempts`, whether an attempt was sent with no reply, `last_error`,
`delivered_ms`, and the resolved recipient ids and names. If the link is live
and nothing older is queued for that recipient, one delivery attempt is made
within a short deadline. `send_message` then answers `delivered` with the
resolved recipient, or `queued`. If the attempt gets a final refusal, it
returns that refusal as an error and writes no notice. The outbox row is kept
in state `failed`, so nothing is left waiting to be sent; the rate cap counts
the row and `message_history` shows it as failed.

**Receiver side.** In one transaction, `mailDeliver` does
`INSERT ... ON CONFLICT DO NOTHING` and then reads the stored row, so a
resend that races a slow first attempt answers `delivered` (today's insert is
a plain `INSERT`, `db/mail.rs:41-59`). The dedupe key is
(`from_daemon_id`, id), and the id must be a UUID. If the stored row with that
id came from another sender, including a local one, the answer is the final
refusal `duplicate_id`, which says nothing about that row. A new message runs
the owner's own rules first: mail group, room archived, harness can read
mail, unread cap 100, inbound rate and byte budget per peer. An existing row
from the same peer skips them and answers `delivered` with the stored
recipient. The receiver resolves a room id to its lead harness at delivery
time (a stated difference from local mail, which resolves at send time),
inserts with the sender's id as primary key (`db/schema.rs:415`) and fires
the mail hook so the normal nudge runs.

`mailDeliver` cannot set `notice`, `aboutMessageId` or `from_daemon_id`. The
receiver sets `from_daemon_id` from the link. Notices are only written by a
daemon about its own outbox.

**The guarantee.** A message is stored at most once per recipient while the
recipient room's record exists and the receiver's database is not restored
from a snapshot. `harness_messages` is left out of the db snapshots
(`db/snapshots.rs:41`), so after a restore the dedupe rows are gone and a
resend can store a message again. `mail_outbox` and `peer_rooms` are left out
of the snapshots too, so a restored sender has lost its queued mail and sends
no notice for it. The sender's view can also be wrong in this case: a
message was delivered, the reply was lost, and then the room was deleted
(the orphan sweep removes the row, `db/sweep.rs:55-70`) or the 7 days passed.
So whenever an attempt was sent and no reply came back, a later failure
notice says "may have been delivered".

The receiver stamps `created_ms` with its own arrival time (sender clocks are
not trusted, and this keeps inbox order monotonic) and keeps the sender's
time in `sent_ms`.

**Ordering.** Guaranteed per (sender daemon, recipient as given): one in
flight per recipient, oldest first. Not guaranteed across recipients. A
transient failure keeps the message at the head for that recipient and
retries with backoff. A final refusal marks it failed and moves on.

| Class | Causes | Effect |
| --- | --- | --- |
| Transient | link down, deadline, `inbox_full`, `rate_limited`, `not_implemented`, `daemon_incompatible`, internal error | Stays queued |
| Final | `not_found`, `archived`, `cannot_read_mail`, `mail_disabled`, `duplicate_id`, `invalid_id`, `invalid_body`, `peer_scope` | Failed, with a notice (the inline attempt: a tool error, no notice) |

**Expiry and notices (D4).** 7 days from send, on the sender's clock. On
expired or failed (except the inline attempt, D4), a notice row goes into the
sending harness's inbox, or the sending room's lead harness if the harness id
is unknown. It is marked `notice: "undeliverable"`, with `aboutMessageId` and
a one-line reason. Its `from_room_id` is the sending room's own id, because
the column is `NOT NULL` (`db/schema.rs:418`), and `from_daemon_id` is null.
It is exempt from the unread cap. A notice never produces a notice. Every
sender-side reader skips rows with `notice` set: the rate count, the outbound
side of `message_history`, `latest_status_by_room` and
`latest_message_from_room`. The nudge for a notice says it is a delivery
notice and names no sender.

**What the sender sees.** `send_message` returns the state.
`message_history` outbound rows for foreign mail come from the outbox, with
`delivery`, `deliveredMs` and `reason`. `read_messages` reports nothing about
undelivered mail but the notice. `latest_status_by_room` must also read the
outbox, or a remote worker's `status:` mail to a desktop director would not
show as "reported ..." on the worker's own daemon.

**Caps** (built in slice 6): 500 queued per destination daemon, 100 queued per
sending room, 120 inbound per 60 s per peer, 16 MiB of inbound mail bodies per
24 h per peer. The unread cap bounds the row count only until the recipient
reads, so the byte budget is what bounds disk growth. Over a rate or budget
the answer is `rate_limited`. Finished outbox rows are purged after 30 days.

## Verbs that act at once

For a foreign target the sender's daemon first applies its own Rooms switch
and rate cap, then needs a live link:

- unlinked: `unknown_daemon`
- link not live: `daemon_offline`
- version mismatch: `daemon_incompatible`

Nothing is queued or retried by the daemon. The owner then runs its own
rules in full: Rooms tool group, the D2 switch (`peer_rooms_disabled`), rate
caps, ceilings, the creator check on the qualified `createdBy`, sign-off
from its own record, and `files.dirty` to its own clients.

The Rooms tool group and the D2 switch are checked before any path is probed.
Today `create_room` probes the path (`verbs/room_create.rs:204-232`) before it
checks the Rooms switch (`:234`).

If the link drops or the deadline passes during a call, the outcome is
unknown: refusal `outcome_unknown`. The daemon retries nothing. Before trying
again the agent must check what happened: after `create_room` or `close_room`
it calls `list_rooms` with `created_by: "me"`, and after `open_harness` or
`close_harness` it calls `list_harnesses`. In both it must see that the peer
is `live` in `daemons`. The tool wording says so.

**Caps across daemons.** The peer asserts the caller's room id, so
per-caller buckets cannot be trusted for a peer. For a `Peer` origin every
rate bucket is keyed by the peer, and all its rooms share it: 5 creates,
5 closes and 10 harness controls per 60 s (the existing numbers,
`verbs/room_create.rs:32-33`, `verbs/room_close.rs:22-23`,
`verbs/harness_control.rs:34-35`). Over one of these the answer is
`peer_cap`. `MAX_OPEN_ROOMS_PER_GROUP` already counts agent-created rooms
whoever created them. A new ceiling of 20 open rooms per peer is added
(`peer_room_ceiling`).

Past the switch, a peer's `createRoom` gets the same path checks as a local
agent's and no other (D9).

The `skein://agent-room-created` toast on the owner names the creating
daemon by its peer label. Slice 8 adds it to that event as an optional
display field, `requesterDaemonLabel`; an app that does not know the field
ignores it, so this needs no `PROTO_VERSION` step.

## Listings

`list_rooms` and `list_harnesses` include linked peers by default. The reply
has a top-level `daemons` list, `{daemonId, hostName, state:
live|stale|offline, asOfMs, hasMore}`, where `hostName` is the peer label.
Each foreign entry has `daemon` and, when it comes from the cache,
`stale: true` (harness phase reads `unknown`).

Each daemon keeps the last successful listing per peer in a `peer_rooms`
cache: id, name, repoRoot, branch, createdBy, archived and retired, only. The
cache is filled only by the daemon's own unfiltered fetch of the peer's full
room list (when the link comes up and on a refresh interval, within the
listing limits below), never from an agent's filtered call. An agent's
filters and `limit` are applied locally, to the cache or to a live reply. A
live fetch that misses a short deadline falls back to the cache. An offline
peer contributes rooms only: `list_harnesses` lists no harnesses of it and
marks the peer `offline` in `daemons`.

**Merged `list_rooms`.** Today the order is open rooms newest first, then
archived ones (`verbs/list_rooms.rs:113-130`), and `since` is a room id in
that listing (`:145-171`). Merged, local rooms come first, then each peer in
link order, each in that same order. The filters (`include_archived`,
`include_retired`, `created_by`, `lifecycle`) apply per daemon; a cached
entry's phase is `unknown`. `limit` is per daemon, and each peer's `hasMore`
is reported in that daemon's `daemons` entry. A `since` cursor applies only to
the daemon it names (bare = local). The other daemons' rooms are left out of
that reply, so paging one daemon never repeats the others' first page; the
`daemons` entries still report each peer's state. The top-level `has_more`
keeps today's meaning, for local rooms.

**Limits on a peer's listings** (proposed): 30 listing requests per 60 s per
peer, and at most 500 rooms (`verbs/list_rooms.rs:24` caps a page at 500)
and 1 MiB per reply. Rows past that are dropped before they enter the cache,
and `hasMore` says so. Over the rate the answer is `peer_cap`.

`get_room` on a foreign room is live only: offline means `daemon_offline`.
`find_rooms_for_path` follows D5. A peer sees every room of the other daemon
in these listings, as local agents do today.

## Approvals boundary

Only a person on a client answers an approval. A peer daemon never does: the
link has no request that grants, reads or changes a sign-off, answers a
permission dialog or answers an approval record.

That boundary holds for link requests only. With the rooms switch on, an
agent the peer starts runs as the daemon user and can reach the local socket,
like any local agent. Only a `Remote` origin is gated
(`dispatch/mod.rs:291-293`). So rooms on voids the boundary in effect.

One disclosure is unavoidable: a forwarded `close_room` refusal
(`not_signed_off`) tells the peer one bit about the sign-off.

## Protocol and PROTO_VERSION

`PROTO_VERSION` is 17 since #344 (`crates/skein-proto/src/lib.rs`), and no
release carries 17 yet. Slice 1 joins it with no bump of its own. An earlier
plan to share the step with approvals slice 1 (#1097) was dropped by Stefan
on 2026-12-23: the link first, approvals last. Later slices need no wire
change. Wire additions:

- `Hello.daemonId`, `ClientKind::Daemon`, `Capability::Peer`,
  `ClientCall::Peer`.
- `HelloReply::Refused.code`, optional.
- Request groups `peers` and `peer`, with their replies, and the
  `PeerRequest` variants.
- The `skein://peers-changed` event payload, `PeersChanged`.
- `daemonId` on `CreatedBy`, `HarnessCreatedBy`, `ClosedBy` and
  `ClosedByRef`.

Refusal codes are strings and are listed in the agent API doc:
`peer_scope`, `peer_only`, `self_link`, `wrong_daemon`, `invalid_link`,
`unknown_daemon`, `daemon_offline`,
`daemon_incompatible`, `outcome_unknown`, `not_implemented`,
`peer_rooms_disabled`, `peer_cap`, `peer_room_ceiling`, `not_found`,
`archived`, `cannot_read_mail`, `mail_disabled`, `duplicate_id`, `invalid_id`, `invalid_body`, `inbox_full`, `rate_limited`,
`internal`, `not_signed_off`, `unsaved_files`.

Golden tests pin every wire addition. A change to a released wire form bumps
`PROTO_VERSION` and strands paired hosts until they run `skeind update`, so
the release notes must say so (remote-mode.md, "Release-notes rule";
CLAUDE.md, Conventions).

Slice 1 defines every wire addition above, including the whole
`PeerRequest` enum. Later slices implement handlers only; unimplemented
variants answer `not_implemented`.

### Wire form decisions (2026-12-24)

Decided by Stefan, 2026-12-24.

- `HelloReply::Refused` gets an optional `code` (see "Link and credential").
- Link, unlink, switch and state changes are one typed event,
  `skein://peers-changed` (see "Notice of changes").
- The caller in a `PeerRequest` also carries optional room and harness names
  (see "Caller identity").
- Peer replies carry the local reply fields minus sign-off, session id, last
  status and links (see "Peer-facing replies").
- The creating daemon's label in `skein://agent-room-created` comes with
  slice 8, not slice 1 (see "Verbs that act at once").

## Threat model

**Assets.** Both hosts and their files as the daemon user. Device and peer
tokens. Mail, room names, folder paths and the sign-off.

**Actors.** A network attacker, a compromised peer host, a compromised
desktop process running as the user, and an agent harness on either side.

| Threat | What the attacker can do | Mitigations | Residual risk |
| --- | --- | --- | --- |
| Rooms switch on: a compromised peer opens a room with a prompt | Run an agent on the other daemon. This is remote code execution as the daemon user. A compromised host B with A's switch on can run code on the desktop | Switch off by default and per direction, per-peer caps and ceiling, toast and `createdBy` naming the daemon, unlink and revoke | With the switch on it is remote code execution by design. The peer can start an agent in any git repository on the other machine (in `current` branch mode, any folder), not only ones already used through Skein (D9). After an unlink with B unreachable, B's switch stays as it was until the pending revoke lands or `skeind peers revoke` is run. It does not stop at the desktop: see below |
| Prompt injection by mail | With only the link on, mail any mail-capable harness; delivery pastes a nudge into a waiting one | Origin daemon id and peer label on every message, no peer text in the nudge, agent instructions say mail is agent output, caps, unlink | An agent may still act on what it reads |
| A peer impersonates its own rooms | Close or control any room on the other side that any of its rooms created | Close still needs the owner's sign-off, which only a person gives | Harness controls need no sign-off. It cannot speak for another daemon's rooms |
| Stolen peer file from the desktop | The thief's connection replaces A's link, receives B's queued mail and the notices meant for A, and answers listings and verbs as A. Also mail into B, list B, and run code on B if B's switch is on | Owner-only file; revoke on B | "Owner-only" does not stop local agents running as the same user. Weaker than the keychain. Accepted: a headless daemon has no keychain |
| A local agent, for example one steered by peer mail | Call `peers.link` or `peers.setRooms` over the local socket, leaving an outbound channel that survives a restart | Every link, unlink and rooms switch change emits an event the app shows as a notice; `peers.list` shows when each was last changed | The same-user risk of P3. A notice is only seen while a client is open, and the rooms switch is a yes only against the peer |
| `peers.mint` over a device connection | Mint a credential with a `peerDaemonId` of the caller's choice | No escalation: a device token is already a full login on that host, and a peer credential can do strictly less. Revoking the device revokes it (D7) | A credential minted over the local socket needs its own revoke |
| Network attacker | Read or forge traffic | TLS key pin plus token, as in P3 | None beyond P3 |
| Replay and duplicates | Resend `mailDeliver` or `createRoom` | Message ids dedupe mail; the daemon never retries `createRoom` | A second `createRoom` after `outcome_unknown` makes a second room if the agent does not check first |
| Flood | Fill inboxes or the disk, or a listing cache | Caps on both ends, 64 KiB bodies, outbox caps, a byte budget, listing limits | A linked peer can use its full caps |
| A chosen message id collides with a row | Try to overwrite a message | Nothing is overwritten. A row from another sender answers `duplicate_id` and discloses nothing | The peer learns that the id exists |
| Disclosure through listings | Read room names, folder paths, branches and prompt first lines | Only linked daemons; the sign-off, session ids and `last_status` are omitted | These cross machines. The sign-off leaks one bit through a close refusal |
| Cloned data folder | Two daemons with one id and one credential replace each other's link | The P3 rule against cloning | The link flaps |

**The reach of rooms on.** Code that runs on the desktop can read every other
host's device token and the peer files. So host B can reach the desktop and
from there host C, despite D6. It can also add devices, peers or switches
that survive switch-off, unlink and revoke.

**What a peer credential can never do.** Each gets a refusal test:

- sign-off, approval records, permission answers, review, files, terminal,
  settings, daemon stop;
- `Subscribe`, and any stream request;
- a hello claiming another kind or capability;
- rooms commands, prompt delivery, workspaces, spawn env, daemon status;
- device management, and peer management (including `peers.mint` and
  `setRooms`);
- `ClientCall::Agent` or `Capture` at the dialer;
- forged notice fields in `mailDeliver`;
- a `signoff`, `session_id` or `last_status` in any reply;
- a room verb with the rooms switch off, refused before any path probe;
- a link or hello under the receiving daemon's own id.

## Proposed decisions not put to the user

- The cap numbers and the 30 day purge.
- Deadlines for a live delivery attempt, a live listing and a forwarded
  verb.
- The reverse direction reuses `ClientCall`.
- The receiver stamps the arrival time.
- The refresh interval of the peer room cache.
- `get_room` is live only.
- `signoff`, `session_id` and `last_status` are omitted over the link, and
  refusals to a peer are coarsened. (Reply fields, links included, were
  decided on 2026-12-24.)
- The full wire set is defined in slice 1.
- `create_room` gets a `daemon` argument.
- Minting for a `peerDaemonId` revokes its earlier peer credentials.
- Unlinking marks that peer's queued mail failed, with a notice.
- A stored message id from another sender is answered `duplicate_id`.
- The inbound byte budget of 16 MiB per 24 h per peer, and the listing limits.
- The app keeps a pending revoke and sends it when the host next connects.
- The daemon never retries `create_room`.

## Slices

Each slice ends with `cargo test --workspace` and
`cargo test --manifest-path app/src-tauri/Cargo.toml` passing. Slices 1 to
6 together are the smallest step that is useful alone ("mail only"): link,
credential, dialer, app switch, routed mail, then expiry, notices, history
and caps. Nothing smaller is useful, because mail needs the link, the
credential and a way to switch it on, and a queued message must not fail
silently. Until slice 7 (listings) an agent learns a foreign room id from a
room link or from the user.

1. **Wire types.**
   Files: `crates/skein-proto` (`peer.rs`, `wire/hello.rs`,
   `wire/client_call.rs`, `request/`, `rooms.rs`, `room_commands.rs`,
   golden tests; no `PROTO_VERSION` bump), plus the stub arms the compiler demands
   in the daemon's exhaustive matches.
   Acceptance: golden tests pin every addition; old room blobs without
   `daemonId` still parse; new groups answer `not_implemented`.
   Depends on: none.
2. **Peer credential and `Peer` origin on the accepting daemon.**
   Files: the new `peer_credentials` table (`db/schema.rs`, new
   `db/peer_credentials.rs`, `db/snapshots.rs`), `devices/` (revoke and
   expiry cascade), `dispatch/context.rs`, new `dispatch/peer_scope/`,
   `dispatch/peers.rs` (mint, list, setRooms, revoke),
   `transport/connection.rs`, `transport/net/upgrade.rs`, `client_router/`,
   `crates/skeind/src/cli/` (`skeind peers`).
   Acceptance: one refusal test per request group for a peer; `Subscribe`
   and a stream request (PTY attach) refused; a hello claiming another kind
   or capability refused; `peer` refused for local and remote origins; wrong
   hello daemon id and own daemon id refused; revoking or expiring the
   minting device revokes the credential and closes the link; a second
   connection replaces the first.
   Depends on: 1.
3. **Peer store and dialer.**
   Files: new `crates/skein-daemon/src/peer_link/`, `Cargo.toml`
   dependency, `dispatch/peers.rs` (link, unlink, setEnabled, change
   events), `client_router/` for `ClientCall::Peer`.
   Acceptance: loopback `wss` tests beside `transport/net/tests/`: link
   goes live, both directions carry a request, restart relinks with no app,
   a paused link does not dial, terminal refusals stop retrying, `Agent` and
   `Capture` calls from the peer are refused, own daemon id refused, the
   peer file is owner-only.
   Depends on: 2.
4. **App: the switch and link state.**
   Files: `app/src/hosts/`, `app/src-tauri/src/commands/`,
   `app/src-tauri/src/hosts/` (`model.rs`, `service.rs`, `store.rs`).
   Acceptance: on mints, stores `peerCredentialId` and links; off unlinks and
   revokes, keeping a pending revoke if the host is unreachable; a re-pair and
   removing a host unlink first; disabling a host sends `peers.setEnabled`,
   and the app resends it on each connect to the local daemon (D8); link
   changes show a notice; link state is shown; the rooms switch is shown and
   set (`peers.setRooms` on A over the local socket, and on B over the app's
   device connection).
   Depends on: 3.
5. **Routed mail, forward path and exactly once.**
   Files: `db/` (`mail_outbox`, `harness_messages` columns, `snapshots.rs`),
   `agent_api/verbs/mail.rs`, `mail_routing.rs`, `prompt_delivery/` (the nudge
   text), new peer handlers, an id parsing helper.
   Acceptance: mail sent while the peer is offline is delivered exactly once
   after it reconnects, in both directions; a lost reply does not duplicate;
   order holds per recipient; an unknown daemon queues nothing; a peer room
   id equal to a local one is not confused; a racing resend answers
   `delivered`; `duplicate_id`, a malformed id and forged notice fields are
   refused; the nudge holds no peer text and peer strings are cleaned.
   Depends on: 3 (4 for use from the app).
6. **Expiry, notices, history states and caps.**
   Files: the outbox sweep, `verbs/mail.rs`, `db/mail.rs`,
   `dispatch/peers.rs` (unlink and revoke fail queued mail),
   `prompt_delivery/` (the notice nudge).
   Acceptance: expiry and a final refusal of queued mail each give one notice;
   a final refusal of the inline attempt is the tool's error, gives no notice
   and leaves a `failed` row; a notice gives none, and sender-side readers
   skip it; an attempt with no reply says "may have been delivered"; unlink
   and revoke fail the acting daemon's queued mail with notices; history
   shows each state and pages over both tables; status mail shows from the
   outbox; each cap, including the byte budget, refuses.
   Depends on: 5.
7. **Qualified `createdBy` and merged listings.**
   Files: `verbs/list_rooms.rs`, `room_listing.rs`, `find_rooms.rs`, the
   `peer_rooms` cache (`db/`, left out of the snapshots).
   Acceptance: a filtered call never changes the cache; paging one daemon
   returns no other daemon's rooms; listings mark an offline peer stale;
   `find_rooms_for_path` defaults to the own daemon and never says
   `safe_to_remove: true` for an offline peer; `created_by: "me"` works across daemons; paging and filters
   work per daemon; listing limits hold; no peer-facing listing reply carries
   `signoff`, `session_id` or `last_status`.
   Depends on: 3.
8. **Forwarded room verbs.**
   Files: `verbs/room_create/`, `room_create.rs`, `room_close.rs`,
   `harness_control.rs`, `agent_api/verbs/close_apply.rs` (the
   `unsaved_files` coarsening), settings for the rooms switch,
   `agent_api/verbs/room_create/record.rs` and `app/src/agentRoomCreated.ts`
   (`requesterDaemonLabel`), `app/src/reopenLabels.ts`, `roomTypes.ts` and
   `harnessTypes.ts` (attribution with a `daemonId` must not resolve to a
   local room).
   Acceptance: refused with the switch off; `close_room` refused unless
   `createdBy` names the peer's room and the owner's sign-off covers HEAD;
   an offline peer gives `daemon_offline` and queues nothing; per-peer caps
   and the ceiling refuse; the switch refuses before any path probe; with the
   switch on, a peer may name any folder a local agent could (D9); the
   `createRoom` reply has no `session_id`; close refusals are coarsened; the tool wording says what to do on `outcome_unknown`.
   Depends on: 4, 7.
9. **Docs and agent wording.**
   Files: `docs/agent-api.md`, `docs/remote-mode.md`, `mcp/specs.rs`,
   `mcp/instructions.rs`, the plugin's `skein-mail` skill, the per-folder
   CLAUDE.md files,
   release notes.
   Acceptance: the refusal codes and arguments are documented; the threat
   points are stated in the user doc.
   Depends on: 1 to 8.

## Slice 1 as built (#1107)

Wire types only. No link exists yet.

- `crates/skein-proto`: `peer.rs` holds `PeerRequest` and its replies,
  `peers.rs` the link management replies and `PeersChanged`, and
  `request/peers.rs` `PeersRequest`.
- `PeerRequest` and its caller refuse unknown fields, so a forged `notice`
  or `fromDaemonId` does not parse.
- `listRooms` takes no arguments: the asking daemon filters and pages. The
  listing replies and `findRoomsForPath` carry `hasMore`.
- Secrets, mail bodies and prompts are redacted in `Debug`.

It failed closed until later slices. Slice 2 changed the first three points,
as marked:

- Both request groups answered `not_implemented` for every origin. Slice 2
  added `peer_only` and `peer_scope` and built part of `peers`.
- The remote-scope claims refused both groups. Since slice 2 a device may
  send `peers`; `peer` is still refused.
- A hello that claims kind `daemon` or capability `peer` is closed without a
  reply, exactly as an unknown value was before. Since slice 2 this holds for
  local and device connections only.
- The in-process client never counts as having `Peer`.
- The app refuses a `ClientCall::Peer`.

## Slice 2 as built (#1108)

The accepting side only. A daemon can mint a credential and serve a peer that
connects with it. At that slice every `peer` command answered
`not_implemented`. The dialing side came with slice 3.

**Credential.**

- Table `peer_credentials`, with the columns listed under "Link and
  credential" (`db/schema.rs`, `db/peer_credentials.rs`). Only the SHA-256 of
  the token is stored. The table is left out of the db snapshots.
- A credential is active when it is not revoked, and its minting device (if
  any) exists and is neither revoked nor expired.
- Mint is one transaction: check that the minting device is active (else
  `unknown_device`, nothing written), revoke the peer daemon's earlier
  credential, insert with the rooms switch off. The old connection is then
  closed. Also refused: `invalid_id` and `self_link`.
- The label is cleaned: one line, no control or invisible characters, at most
  64 characters. Empty becomes "daemon".
- Revoking a device revokes its credentials in the same transaction. Expiry is
  found by the 5 s sweep of the network listener. The upgrade also checks the
  minting device itself, so it does not wait for the sweep.

**Origin.** `ConnectionOrigin::Peer { peer_daemon_id, credential_id }`, taken
from the credential. The `/ws` upgrade looks a token up in `devices` first,
then in `peer_credentials` (`transport/net/upgrade.rs`, `admitted.rs`).

**Two layers, one check** (`dispatch/peer_scope/`). A peer may send the `peer`
group only (`peer_scope`); no other origin may send it (`peer_only`). The
dispatcher runs the check before the remote gate and any handler. The
connection layer runs the same check before it opens a stream. It also answers
`Subscribe` with `peer_scope` and ignores `StreamClose`
(`transport/connection.rs`).

**Hello** (`transport/hello.rs`). A peer's hello must name the credential's
daemon id, be kind `daemon` and claim capability `peer` only. Refusal codes,
checked in this order: `self_link`, `wrong_daemon`, `peer_scope`. A protocol
version mismatch is refused first, with no code. The router registers the
connection with the daemon id and `Peer` only.

**One live connection per credential.** It takes two steps
(`devices/peer_connections.rs`):

- At the upgrade the connection is registered as **pending**. It replaces
  nothing. A revoke, a device revoke and the expiry sweep close pending
  connections too. A credential has at most 8 pending; one more gets 429.
- When its hello is accepted it is **activated**, before the `ok` reply is
  sent. The older active one is then closed with reason `replaced`. A
  connection already closed does not activate and is not served.

So a plain request with a good token, a refused hello, another protocol
version or a silent connection leaves the live link alone.

**The `peers` group** (`dispatch/peers.rs`), for the local socket and for a
device:

- `mint` records the minting device; over the local socket there is none.
- `list` shows every accepted credential, inactive ones too, as `skeind
  devices` does with revoked devices: active ones first, then inactive, each
  oldest first, so one daemon can be on several rows. An active one is `live`
  (a connection is activated, so its hello was accepted) or `offline`. An
  inactive one is `refused`, with `roomsAllowed` false and its reason:
  `revoked` (revoked, or its minting device revoked or gone) or `expired` (its
  minting device expired). Once the expiry sweep has revoked it, an expired
  one reads `revoked`; that is accepted.
- `setRooms` and `revoke` answer `unknown_daemon` or `invalid_id`. `revoke`
  is idempotent.
- `link`, `unlink` and `setEnabled` are `local_only` for a device. Over the
  local socket they were `not_implemented` until slice 3.
- `skein://peers-changed` came with slice 3.

**On the host.** `skeind peers`, `skeind peers rooms <daemonId> on|off` and
`skeind peers revoke <daemonId>` (`crates/skeind/src/cli/`).

```mermaid
flowchart TD
    A["1. Token at the upgrade"] --> B["2. Register as pending"]
    B --> C["3. Hello, then activate"]
    C --> D["4. Each frame"]
    D --> E["5. Dispatcher"]
    E --> F["peer handler: not_implemented"]
```

*Figure 3: what the accepting daemon checks for a peer connection, in order.*

1. The token must belong to an active peer credential, else 401.
2. The connection is registered as pending, else 401 (revoked) or 429 (too
   many pending). Nothing is replaced.
3. The hello must match the credential, else it is refused with a code. An
   accepted one activates the connection, which closes the older one.
4. A `Request` or `RequestNow` must be in the `peer` group. `Subscribe` is
   refused.
5. The dispatcher runs the same origin check again, then calls the handler.

Renders: "Slice 2 as built (#1108)". Non-normative: the text is
authoritative.

**Left for slice 3, and done there:** the refused hello's `code` and the close
reason `replaced` in `skein-client`, and a call to one peer
(`ClientRouter::call_daemon_peer`). Slice 4 does what was left for the app's
link switch: it skips `refused` accepted entries.

## Slice 3 as built (#1109)

The dialing side. A daemon stores its links, dials them and answers what the
other daemon asks over them. The app's switch came with slice 4. At that
slice every `peer` command still answered `not_implemented`.

**Peer file** (`peer_link/store.rs`). One file per link,
`<data_dir>/peers/<daemonId>.json`: `daemonId`, `address`, `port`, `keyHash`,
`token`, `label`, `roomsAllowed`, `enabled`, `changedMs`.

- Owner-only from the moment it is created (`owner_only_file.rs`, shared with
  the TLS key). A write goes to a temp file, is synced, then renamed.
- `peers.link` refuses `invalid_id`, `self_link` and `invalid_link` (address,
  port, key hash or token unusable). The label is cleaned like a mint's.
- A file that is unreadable, unparseable, inconsistent or not owner-only is
  never dialed. It is listed as `refused` (`bad_peer_file`, or `self_link`
  when it is named after this daemon). `unlink` or a new `link` clears it.
- Leftover temp files are deleted at load, since they can hold a token. Other
  file names are ignored.

**Operations** (`peer_link/links.rs`, `dispatch/peers.rs`):

| Request | Effect on the dialed link | Announces |
| --- | --- | --- |
| `link` | Stores and dials, replacing an earlier link: rooms off, enabled | `linked`, with the state |
| `unlink` | Deletes the file, ends the connection | `unlinked` |
| `setEnabled` | Stores it; pauses or dials again. The current value does nothing | `paused` or `resumed`, with the state |
| `setRooms` | Stores the switch, without reconnecting | `roomsOn` or `roomsOff`, when it changes |
| `list` | Dialed links by daemon id, then the accepted credentials | nothing |

`setRooms` sets both directions: the dialed link and the active accepted
credential, each if there is one. Both are attempted even if one fails, and it
is `unknown_daemon` only when there is neither. The accepting side now
announces `minted`, `revoked` and its rooms switch too
(`devices/peer_events.rs`), including a revoke that comes from a device revoke
or expiry. A change of a dialed link's state is announced as `state`, only
when the state or reason differs.

**States and retries** (`peer_link/dial.rs`, `outcome.rs`):

```mermaid
stateDiagram-v2
    state "enabled" as on {
        [*] --> connecting
        connecting --> live : 2
        connecting --> offline : 3
        connecting --> incompatible : 4
        connecting --> refused : 5
        live --> offline : 3
        live --> refused : 5
        offline --> live : 2
        offline --> incompatible : 4
        offline --> refused : 5
        incompatible --> live : 2
        incompatible --> offline : 3
        incompatible --> refused : 5
    }
    [*] --> on : 1
    [*] --> paused : stored paused
    on --> paused : 6
    paused --> on : 7
```

*Figure 4: the states of one dialed link. `unlink` removes it from any state.*

1. A link starts dialing: `peers.link`, or daemon start with an enabled file.
2. The hello is accepted and the answering daemon id is the linked one.
3. The attempt fails or the connection is lost. Retried after 1, 2, 5, 10,
   then 30 s, never sooner than a `Retry-After`. A connection that stayed live
   30 s starts the table again.
4. The other daemon speaks another protocol version. Retried every 30 s,
   because it may be updated.
5. A refusal that retrying cannot fix. The task ends.
6. `setEnabled` false, also on a refused link. A link whose file is unusable
   (`bad_peer_file`, or `self_link` for a file named after this daemon) cannot
   be paused: the request is refused with that reason.
7. `setEnabled` true dials again.

Renders: "Slice 3 as built (#1109)". Non-normative: the text is authoritative.

The reasons are our own words. Nothing the other side sent reaches a state, an
event or a log.

| Reason of `refused` (dialed link) | Meaning |
| --- | --- |
| `unauthorized` | The token is not accepted |
| `revoked`, `expired` | The other daemon closed the connection for that |
| `replaced` | A newer connection with the same credential took over |
| `key_mismatch` | The TLS key is not the pinned one |
| `bad_endpoint`, `tls_setup` | The stored address or key hash cannot be used, or TLS could not be set up |
| `self_link`, `wrong_daemon` | This daemon itself, or another than the linked one, answered or was named in the hello |
| `peer_scope` | The hello claimed more than the credential may |
| `refused` | The hello was refused with a code this side does not know |
| `bad_peer_file` | The peer file is unusable (see above) |

`replaced` is terminal because a dialer holds one connection at a time, so
something else holds the credential (a copied data folder or a stolen peer
file). Retrying would make the two replace each other for ever. The user links
again, or pauses and resumes for one more try. A refusal is not stored, so a
daemon restart also tries a refused link once more.

**What is answered.**

- A to B: `PeerLinks::request` sends a `peer` request over the live connection.
  It answers `unknown_daemon`, `daemon_offline` (paused and refused too),
  `daemon_incompatible` or `outcome_unknown` (timed out, or the connection
  closed under it). B's own refusal comes back as B's answer. Mail and
  listings call it (slices 5 and 7).
- B to A: the dialer serves `ClientCall::Peer` only, under a `Peer` origin with
  no credential id, at most 32 at once (`rate_limited` past that). `Agent` and
  `Capture` calls are refused `peer_scope` and reach no client.
- On B, `ClientRouter::call_daemon_peer` sends to that daemon's connection and
  no other. A connection told to close (replaced, revoked, expired) counts as
  gone at once.

**Startup and shutdown.** `Daemon::build` reads the peer files. `skeind` calls
`peer_links.start` once its servers are attached, with or without `--listen`
or an app. `Daemon::shutdown` stops the links first, before any harness, so no
peer asks anything of a stopping daemon; the stop is final.

**Not announced.** An accepted peer connecting or dropping emits no event;
`peers.list` and `skeind peers` show it.

**Known limits.**

- A call that arrives in the instant between connect and the dialer taking
  calls is refused.
- `outcome_unknown` is also the answer for a connection that closed just
  before the request was sent.
- A handler still running when its link is paused, unlinked or replaced is not
  aborted. The connection closes at once and the handler's answer goes nowhere.
- tungstenite's trace records would print the token (the upgrade request) and
  message payloads. `skeind`'s log filter drops them whatever `RUST_LOG` says,
  and the desktop app has the same one, which also keeps a remote host's device
  token out of `skein.log` (`skein-daemon/src/log_filter.rs`, used by
  `skeind/src/logging.rs` and the app's `setup/logging.rs`).

**For the next slices.** The app switch (#1110) calls `link`, `unlink` and
`setEnabled` over the local socket and shows `skein://peers-changed`. Routed
mail sends over `PeerLinks::request` from A and `call_daemon_peer` from B, and
adds the `peer` handlers.

## Slice 4 as built (#1110)

The app's side. Settings, Hosts has the "Link daemons" switch, the two rooms
switches and the link state (`app/src-tauri/src/hosts/link.rs`,
`app/src/hosts/`). Nothing on the daemons changed for it. Agents could first
use the link with slice 5.

**`hosts.json`** has two new optional fields per host, both absent when empty.
Neither is a secret, and no token is in the file.

- `peerCredentialId`: the credential this host minted for the local daemon.
- `pendingRevoke`: a credential that is still to be revoked on the host.

The webview gets neither id, only `revokePending`.

**Commands.**

| Command | What it does |
| --- | --- |
| `hosts_set_linked {daemonId, linked}` | Turns the switch of a host on or off. On for a linked host links anew |
| `peers_list {daemon?}` | `peers.list` of the local daemon, or of the named host |
| `peers_set_rooms {daemon?, daemonId, allowed}` | `peers.setRooms` on the local daemon, or on the named host |

`mint`, `link`, `unlink`, `setEnabled` and `revoke` have no command. The host
service sends them itself, so the peer token never reaches the webview. It goes
from the mint answer straight into `peers.link`. Each of these requests has a
10 s deadline, because the service holds its one lock meanwhile.

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant App as Desktop app
    participant B as Host B daemon
    participant A as Local daemon A
    U->>App: switch "Link daemons" on
    App->>B: peers.mint
    B-->>App: token and credential id
    App->>App: save peerCredentialId
    App->>A: peers.link with the token
    A->>B: dials and holds the link
    U->>App: switch off
    App->>A: peers.unlink
    App->>App: the id becomes pendingRevoke
    Note over App,B: waits here while B is not connected
    App->>B: peers.revoke with that id
    App->>App: clear pendingRevoke
```

*Figure 5: turning the switch on and off. The revoke waits for the host.*

1. The user turns the switch on. The host must be enabled and connected, and
   the local daemon must have answered its hello, else `not_connected` or
   `local_unavailable`.
2. The app asks B for a credential, naming A's daemon id and host name ("Skein
   desktop" if it has none).
3. B answers with the token and the credential id.
4. The app saves the id first, so a credential in use is never unknown to it.
   If the save fails, it tries to revoke the credential and stops.
5. The app gives A the address, port, key hash, token and the host's name. If A
   does not take it, the id moves to `pendingRevoke`, the revoke is tried and
   the error is `link_failed`.
6. A dials B and keeps the link, with or without the app.
7. The user turns the switch off.
8. The app unlinks A first. If that fails, nothing changes.
9. The id moves to `pendingRevoke`.
10. The app revokes it on B, at once if B is connected, else later.
11. B has taken it (`unknown_daemon` counts), so the field is cleared. On any
    other failure it stays.

Renders: "Slice 4 as built (#1110)". Non-normative: the text is authoritative.

**When a pending revoke is sent:** right after the unlink or the failed link,
after a pairing, when the host connects, and when the local daemon connects. It
needs the host connected and A's daemon id known.

**Other steps.**

- **Re-pair** (D7): once the host has answered the pairing, the app unlinks A.
  As soon as the old link is gone, it moves the credential id to
  `pendingRevoke` and saves that, so a pairing that fails after this point
  still revokes it at the next connect. A failed unlink is only logged. The
  new link is not made by itself.
- **Disable and enable** (D8): the app saves the flag, then sends
  `peers.setEnabled`. On each connect of the local daemon it sends the current
  flag for every host again, so a lost request does not last. A disabled host
  can be unlinked but not linked.
- **Remove:** the app unlinks A first. Any failure other than `unknown_daemon`
  stops the removal (`link_failed`, nothing removed), also for a host the app
  knows no link of. So no host can be removed while this computer's daemon is
  unreachable. Then it revokes
  on B if B is connected (a failure is only logged), and deletes the entry and
  the device token.

**What the UI shows.** A host is linked when A's own list has a `dialed` entry
for it. A rooms switch shows on when any active entry for that peer allows
rooms, the dialed link or an accepted credential (`refused` ones do not
count), because `setRooms` sets both. The lists are read again on `skein://peers-changed`, when the
local daemon reconnects and when a host connects.

- The link state: `linked` (live), `connecting`, `offline`, `paused`, `version
  mismatch`, `refused` (with the reason in words and a "Link again" button) or
  `not linked`. `checking` and `unknown` show before a list has come back.
- A line while a revoke is pending.
- When linked, or when only an accepted credential exists (the host dials this
  computer), two rooms switches: "NAME may open rooms on this computer" (set
  on A) and "This computer may open rooms on NAME" (set on B, so it needs B
  connected). Turning one on asks first and says that it gives full control of
  the account. Turning one off is immediate.
- Before an unconnected host is removed, the question names
  `skeind peers revoke <this computer's daemon id>`.

**Notices.** The app turns `skein://peers-changed` into a toast. A rooms-on
notice stays until closed, because a machine can then run commands on another
and a 6 s toast is easy to miss (decided by Stefan, 2026-12-27).

| Sent by | Notice | No notice |
| --- | --- | --- |
| The local daemon | `linked`, `unlinked`, `paused`, `resumed`, `roomsOn`, `roomsOff`, `minted`, `revoked`, and `state` when `refused` or `incompatible` | `state` for `connecting`, `live`, `offline` |
| A host, about this computer | `roomsOn`, `roomsOff` | all others: they repeat what this computer says |
| A host, about a third daemon | `linked`, `unlinked`, `roomsOn`, `roomsOff`, `minted`, `revoked` | `paused`, `resumed`, `state` |

No notice is shown before the local daemon id is known.

**Known limits.**

- A failed or timed-out `peers.link` can leave a `refused` link on A: A may
  have stored it, and the app then revokes its credential. It stays until the
  host is linked again or the switch is turned off. A "Link again" that fails
  leaves the old link `refused` the same way, because the mint revoked its
  credential.
- A `peers.mint` whose answer is lost leaves an unused credential on B, until
  the next mint or a revoke.
- A host removed while unreachable keeps the credential until
  `skeind peers revoke` is run on it, or the minting device is revoked (D7).
- An accepted peer connecting or dropping emits no event, so there is no notice
  for it.
- If saving `hosts.json` fails right after the link was dropped on this
  computer (or the app dies between the two), the credential id stays stored
  but not pending. The host's credential stays valid, unused, until the next
  Link or Remove.

## Slice 5 as built (#1111)

An agent sends to `<daemonId>/<roomId or harnessId>` and the mail arrives once,
in order, in either direction, also after the other side was offline. What
agents see is in [agent-api.md](agent-api.md), "Mail between linked daemons".
Picture for users:
[explainers/mail-between-daemons.html](explainers/mail-between-daemons.html).

Expiry, delivery notices, the history of sent mail and the caps came with
slice 6 (below).

**Pieces.**

- `peer_ids.rs`: parses and forms qualified ids.
- `peer_mail/directory.rs`: who is linked, and the locally stored label. When
  both daemons link each other, the dialed link's label wins.
- `peer_mail/transport.rs`: one attempt, over the dialed link if it is live,
  else over the accepted connection. Both can exist.
- `peer_mail/outcome.rs`: what an answer means. Only the final codes of the
  table above end a message. Any other answer, known or not, is retried.
- `peer_mail/router.rs`: the queue. `peer_mail/receive.rs`: `mailDeliver`.
- `peer_mail/wiring.rs`: builds these and binds the live signals.
- `db/mail_outbox.rs`: the outbox table. `db/mail_receive.rs`: the receiver's
  insert into `harness_messages`.

**Sending.** One task owns the queue and is the only one that inserts rows, so
no newer message can pass an older one between the insert and the attempt. The
send order is the row's sequence number, not a clock. A lane is (daemon,
recipient as given) and has one message in flight; at most 8 lanes per daemon
send at once. The attempt inside `send_message` waits 3 s, one from the queue
30 s. A lane that fails waits 1, 2, 5, 10, then 30 s.

The life of one outbox row is Figure 6, under "Slice 6 as built".

A link that becomes live, dialed or accepted, wakes the queue and ends the
waits. While the link is down nothing is sent and a failure sets no
new wait. The attempt
survives a caller that hangs up. On shutdown the queue stops before the links;
an attempt cut off there counts as unanswered.

**Receiving.** In this order: ids and body (`invalid_id`, `invalid_body`); a
known message id, answered from the stored row whatever has changed since, or
`duplicate_id`; the owner's rules; one transaction that checks the id again,
then the caps, and inserts. The arrival time is the receiver's clock, or
one millisecond past the newest one from the same daemon to the same harness
when the clock is not later than that. So these times strictly increase: a
clock that steps back cannot reorder that mail or make `since` skip one. A message id must be a UUID in canonical form, so one
UUID cannot be two keys. A failure of our own answers `internal`, which the
sender retries.

**Differences from the text above.**

- `invalid_body` (empty, or over 64 KiB) is a new final code. Without it a
  body that can never be stored would be retried for ever. `internal` is a new
  transient one. Codes are strings, so this is no wire change.
- A sending room or harness whose own id has a hand-made form is refused
  `invalid_id` when it sends, and nothing is queued.
- The nudge names no machine, only "another machine" (see "Nudge text"). The
  app's unread badge shows the label.
- The sender's Live Context feed gets its `message_out` row when the message is
  sent or queued, not when it arrives.

**Limits.**

- Exactly once holds as "The guarantee" says. In addition sqlite runs with
  `synchronous=NORMAL`: a power cut or OS crash can lose the last commits, so
  a message answered `delivered` or `queued` just before one can be lost. Local
  mail has the same limit. A daemon that crashes or is killed loses nothing.
- An attempt that timed out may still be running on the other side. If the
  repeat is refused for good in that moment (the room was just archived), the
  first can still be stored while the row says `failed`. `unanswered` keeps
  that possibility, and the notice and `reason` say "may have been
  delivered".

## Slice 6 as built (#1112)

Queued mail now ends: it is delivered, refused, expired or cut off by an
unlink. The sender is told about the last three. `message_history` shows what
a room sent to a linked daemon, and both ends have caps. What agents see is in
[agent-api.md](agent-api.md), "Mail between linked daemons". No wire type
changed and no column was added.

**Pieces.**

- `peer_mail/notice.rs`: the words for each code, and the notice's one line.
- `peer_mail/inbox.rs`: which harness is told, and the mail-changed signal.
- `peer_mail/router/sweep.rs`: ends queued rows that will not be delivered,
  and purges old rows.
- `db/mail_undelivered.rs`: ends a row and writes its notice.
- `db/mail_caps.rs`: the send caps, counted and inserted in one transaction.
  Local sends go through it too.
- `db/mail_history.rs` and `agent_api/verbs/mail_history.rs`: one history over
  `harness_messages` and `mail_outbox`.
- `db/schema.rs`: an index on `harness_messages` by sending daemon, for the
  per-peer caps.

**How a row ends.**

```mermaid
stateDiagram-v2
    [*] --> queued : 1
    queued --> sending : 2
    sending --> queued : 3
    sending --> delivered : 4
    sending --> failed : 5
    queued --> expired : 6
    queued --> failed : 7
    delivered --> [*]
    failed --> [*]
    expired --> [*]
```

*Figure 6: the life of one outbox row. `sending` is not a stored state: the row
stays `queued` with its attempt counted.*

1. `send_message` writes the row, or it is there from before a restart.
2. The link is live, nothing older waits for that recipient, any wait after a
   failure is over, and the row is not expired. The attempt is written to the
   row before anything is sent (`attempts` and `unanswered` go up).
3. The other side answered "not now", or nothing was sent (`unanswered` goes
   down again), or no answer came (`unanswered` stays up). It is tried again
   with the same message id.
4. The other side has it, now or from an earlier attempt. Nobody is told
   beyond the history.
5. A final refusal. The inline attempt: the tool's error, no notice. An
   attempt from the queue: a notice with the refusal's code.
6. 7 days passed since the send: a notice with the code `expired`.
7. The daemon is no longer linked in either direction: a notice with the code
   `unlinked`.

Renders: "Slice 6 as built (#1112)". Non-normative: the text is authoritative.

**Expiry.** `expires_ms` is 7 days after the send. An expired row is never
sent. The queue looks for expired rows at start, every 60 s and before it
sends more. A message behind an expired one then goes at once.

**Unlink.** This covers unlink, revoke, and revoke or expiry of the device
that minted the credential. The daemon ends its queued mail for the other one
only if neither a dialed link (in any state, also paused or refused) nor an
active credential is left. So a side whose credential the other daemon revoked
keeps its queue until it expires or the two are linked again. At start, mail
queued for a daemon that is no longer linked is ended the same way.

If the folder of stored links (`peers/`), or an entry of it, could not be read
at start, a link may be missing. Until the daemon restarts, a daemon with
neither a link nor a credential found then reads as unknown, not as unlinked:
its queued mail stays and expires as usual, and a send to it fails with an
internal error.

**The in-flight rule.** The sweep never ends a row whose attempt is running.
The answer settles the row first. If it is still queued after that, it is
ended then.

**Exactly one notice.** The move from `queued` to `failed` or `expired` and
the insert of the notice are one transaction, and the move only applies to a
row that is still `queued`. So there is one notice per message, also across a
crash. If the notice cannot be written, the row stays `queued` and is looked at
again. A notice never produces a notice.

**Who is told.** The sending harness, if it is still in the sending room. Else
the room's lead harness, the same one a send to the room id would pick. Else
nobody: the row only changes state.

**The notice.** A `harness_messages` row with `notice` = `undeliverable`,
`aboutMessageId` = the outbox id, the sending room as `fromRoomId` and no
harness or daemon. The body is one line in Skein's own words. No text from the
other daemon goes into it. It is one of two forms:

- `Your message <id> to <address> was not delivered: <words> (<code>).`
- `Your message <id> to <address> may have been delivered, but Skein got no
  confirmation and has stopped trying: <words> (<code>).`

The second is used when an attempt was sent and got no answer. The nudge says
"You have 1 new delivery notice in Skein. Call read_messages." and names no
sender. The app's unread badge lists "Skein (delivery notice)".

Notices do not count as sends: the rate count, the outbound side of
`message_history`, the room's last status and its latest message all skip
them. They do not count towards the 100 unread, and the unread cap never
blocks them.

**Caps.**

| Cap | Number | Checked | Answer |
| --- | --- | --- | --- |
| Sends from one room, local and linked together | 30 in 60 s | Sender, in the insert's transaction | Tool error: `rate limit: ...` (local), `rate_limited: ...` (linked) |
| Queued for one destination daemon | 500 | Sender, same transaction | Tool error `outbox_full` |
| Queued from one sending room | 100 | Sender, same transaction | Tool error `outbox_full` |
| Unread in one harness's inbox | 100 | Receiver (and local sends), in the insert's transaction | Tool error (local), `inbox_full` (linked) |
| Messages stored from one peer | 120 in 60 s | Receiver, same transaction | `rate_limited` |
| Body bytes stored from one peer | 16 MiB in 24 h | Receiver, same transaction | `rate_limited` |

`inbox_full` and `rate_limited` over the link are transient: the sender keeps
the message and retries. `outbox_full` is a local tool refusal, not a wire
code. A message id the receiver already has is answered before any cap.

**History.** `message_history` merges both tables into one order: `createdMs`,
then id, and `since` pages over both. An outbound row for a linked daemon
comes from the outbox, with `to`, `delivery` (`queued`, `delivered`, `failed`,
`expired`), `deliveredMs` and `reason`. `reason` is the last error, with "may
have been delivered" added as above. Only a code this side knows is shown (the
lists in `peer_mail/outcome.rs`: the final codes, the transient ones and this
daemon's own); any other answer of the other daemon reads
`refused`. Notices appear only as inbound mail, and
never with `with`. A `status:` message in the outbox counts as the room's last
status.

**Purge.** A finished row (`delivered`, `failed`, `expired`) is deleted once
it was created more than 30 days ago. A queued row is not purged.

**Differences from the text above.**

- Unlink and revoke fail queued mail only when the daemon is not linked in
  either direction.
- `expired` and `unlinked` are reason codes of this daemon, not wire codes.
  In `message_history` an expired row's `reason` is its last error, not
  `expired`; `delivery` says that it expired.

**Limits.**

- A receiver whose clock stepped back rate limits a busy peer until its clock
  catches up.
- Deleting a room removes its stored mail, which frees that peer's budget.
- The 30 days of the purge count from sending, not from finishing. After the
  purge a `status:` message sent to another daemon no longer shows as the last
  status, and its id is no longer a valid `since`.
- There is no notice when the sending room is gone or has no harness that can
  read mail.
- `with` a room on another daemon does not match mail addressed to a harness
  id until it is delivered.
- Two messages stored in the same millisecond are ordered by id, so a reader
  that polls between them can miss one.
- Once a sent `status:` mail is purged, an older local one can show as the
  room's latest.

## Slice 7 as built (#1113)

An agent's listings include the rooms of linked daemons, in either direction.
What agents see is in [agent-api.md](agent-api.md), "Listings across linked
daemons". No wire type changed.

**Pieces.**

- `peer_link/route.rs`: the one way to ask a peer. The dialed link first, then
  the accepted connection. Mail uses it too.
- `peer_rooms/serve.rs`: the owner side. Answers `listRooms`, `getRoom`,
  `listHarnesses` and `findRoomsForPath` about its own rooms only.
- `peer_rooms/clean.rs`: the asker's check of every reply before any use.
- `peer_rooms/refresh.rs`: fills the cache. `db/peer_rooms.rs`: its table.
- `peer_rooms/limits.rs`: the caps, for both ends.
- `agent_api/verbs/peer_listing.rs` and `list_rooms/peers.rs`: asking and
  merging for the agent verbs.

**The cache.** The table `peer_rooms` holds one row per linked daemon: id,
name, repo root, branch, `createdBy`, archived and retired for each room. It
is left out of the database snapshots. Only the refresher writes it, from its
own `listRooms` request. An agent's call only reads it.

The refresher asks a peer when a link comes up and then every 60 s, with a
10 s deadline, and only while the link is live. It stores a reply only if the
daemon is still linked. A `listing_disabled` answer deletes that daemon's
cache. Any other failure leaves it as it was. An agent's call that is answered
`listing_disabled` wakes the refresher, which deletes the cache without asking
the peer again. The cache of a daemon no longer
linked in either direction is deleted at start, every 60 s and on unlink.

**A merged `list_rooms`.** Only this verb reads the cache.

```mermaid
flowchart TD
    A["Agent calls list_rooms"] -->|1| B["Read local rooms"]
    B -->|2| C["Ask each linked daemon, all at once"]
    C -->|3| D["Answered in time: live"]
    C -->|4| E["No answer, cached: stale"]
    C -->|5| F["No answer and no cache, or listing_disabled: offline"]
    B -->|7| M
    R["Refresher"] -->|6| K[("peer_rooms cache")]
    K -->|read| E
    D -->|7| M["One reply"]
    E -->|7| M
    F -->|7| M
```

*Figure 7: how a merged listing is built. Only the refresher fills the cache.*

1. An agent calls `list_rooms`. The local rooms are read, filtered and paged.
2. Every linked daemon is asked at the same time, with a 3 s deadline each.
3. A daemon that answers in time is `live`. Its reply is checked, then
   filtered and paged here.
4. With no answer, the cached rooms are used. The daemon is `stale` and each of
   its rooms has `stale: true`. A `listing_disabled` answer does not count as
   no answer here (step 5).
5. With no answer and no cache, the daemon is named `offline` and none of its
   rooms are shown. The same goes for `listing_disabled`, even with a cache.
6. The refresher fills the cache from its own requests. An agent's call never
   does.
7. Local rooms come first, then each daemon's. `daemons` has one entry for
   each linked daemon. The `last_status` of each row on the page is read from
   this daemon's own mailbox.

Renders: "Slice 7 as built (#1113)". Non-normative: the text is authoritative.

**States.**

- `live`: the daemon answered this call. A daemon that the call does not need
  to ask (another daemon is being paged) is `live` when the link is up.
- `stale`: what is known of it comes from the cache, and `as_of_ms` says from
  when.
- `offline`: no answer, and nothing of it is shown.

The other verbs ask live only. `get_room` on a foreign room and
`find_rooms_for_path` with `daemon` refuse when there is no answer.
`list_harnesses` shows no harnesses of such a daemon.

**Limits.**

- A reply carries at most 500 rows and 1 MiB of rows. Both ends apply this.
  Rows are kept in order and cut at the first one that does not fit.
- One daemon may make 30 listing requests in 60 s, over all four requests
  together. Over that the answer is `peer_cap`. Each agent listing that asks
  it counts, and so does each fetch of the refresher.
- Every string of a reply is made one line and capped. An id, phase or match
  kind that does not have a known form is dropped or reads as unknown.

**Choices the design left open.**

- A `daemons` entry has a `reason` when it is not `live`, a code of this
  daemon's own. It has `unreadable_rooms` when known.
- With the owner's Directory tool group off, the answer is `listing_disabled`.
  The asker shows none of that daemon's rooms, cached ones included.
- When the other daemon gives no answer, `find_rooms_for_path` with `daemon`
  is a refusal, never an empty list.
- `get_room` on a foreign room says that the sign-off is not shared.
- `list_rooms` gives `last_status` for local and linked rooms, live or cached.
  It comes from this daemon's mailbox, where the sender is matched on daemon and
  room id. `PeerRoomSummary` does not carry it.
- Agent-facing field names are snake_case, like the rest of these verbs:
  `daemon_id`, `host_name`, `as_of_ms`, `has_more`.
- A cached room's `lifecycle` is `archived` or `unknown`.

**Known limits.**

- The cache can be up to 60 s old. A room that a peer created just before it
  went offline can be missing from it.
- A room whose id has a hand-made form is left out, and `has_more` says so.
- When the peer dropped rows over its cap, `has_more` stays true on the last
  page. Those rows cannot be reached.
- The `get_room` reply has no `has_more`. A harness left out of it is not
  reported.

## Risks

- The reverse direction puts peer requests on a channel built for client
  calls. Routing to the wrong connection would send a peer request to a
  client.
- Every place that compares a bare room id is a place to confuse a peer room
  with a local one. The tests in slices 5, 7 and 8 must cover each.
- A wire change strands hosts. Slice 1 takes it once, inside the unreleased
  `PROTO_VERSION` 17.
- Rooms switched on is remote code execution.

## Acceptance mapping

| #586 acceptance line | Section | Slice |
| --- | --- | --- |
| Mail to an offline daemon is delivered exactly once after it reconnects | Store-and-forward mail (see "The guarantee") | 5, 6 |
| Forwarded `close_room` needs a qualified `createdBy` and the owner's sign-off | Caller identity, Ids for agents, Verbs that act at once | 8 |
| Room verbs against an offline peer return "daemon offline" and queue nothing | Verbs that act at once | 8 |
| `list_rooms` marks an offline peer's rooms stale; `find_rooms_for_path` never reports them safe to remove | Listings, D5. Deviation: `find_rooms_for_path` does not merge peers; it answers about one peer only when asked | 7 |
| A peer credential is refused outside the routed set and for sign-off | Link and credential, Approvals boundary, Threat model | 2, 3, 5, 7, 8 |
| Both cargo test suites pass | Slices | all |
