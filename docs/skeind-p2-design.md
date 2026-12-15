# skeind P2a: the daemon owns the harness lifecycle (#583)

Status: design decided 2026-11-12. Slices 1 to 4 implemented (#729,
#730, #731, #732); slices 5 and 6 not yet.
Epic: #575. Design: docs/skeind-design.md. Recon:
docs/skeind-recon.md (section 2 rows 6, 14-18, 28-30, 37, 45, 46, and
section 8).

#583 is a prerequisite of #584 (socket, reattach, snapshots) and #585
(transport). Today a daemon with no client cannot work: argv, ports,
event logging, the phase machine and mail delivery all live in the
TypeScript frontend, rooms are saved wholesale by the client, and every
agent token is revoked at boot. #583 moves what unattended operation
needs into skein-daemon.

The daemon is still embedded in the app after #583. Nothing survives a
UI restart yet. #583 only makes the daemon able to run a harness with
no client attached. Surviving the restart is #584.

Since #800 the daemon is no longer embedded: skeind is a separate process
and the app is a socket client (D1 of skeind-p2b-design.md). The
paragraph above is the state at #583.

## Today

| Concern | Owner today | Where |
| --- | --- | --- |
| Argv per kind, resume argv | Daemon since slice 2 (#730); before it, the frontend | `harness_argv/`; the app calls `harness_fresh_cmd` (since #758 batch 2 it no longer calls `rooms_resume_cmds`; `harness_resume_cmd` was removed by #759: a restart is the `restartHarness` room command, see "Desired run state and two-way reconcile (#759)"). `harnessCmd.ts` keeps only `isOpencodeV2` and the Hermes profile constant |
| Spawn defaults (shell, cwd, agent) | Daemon since slice 2 (#730); before it, the frontend held the agent | `default_agents` in the daemon's `settings.json`; `default_shell_impl`, `default_cwd_impl`. `prefs.ts` `defaultAgents` survives only as the legacy import source |
| opencode port, sidecar | Daemon since slice 2 (#730); before it, the frontend | Until #754 the port was allocated inside the argv commands; since #754 the argv commands pick none and the spawn picks it (`SpawnPlan::from_record`) and reports `opencodePort`. The spawn (`ensure_running` since slice 3, `pty_spawn` before) probes the version and starts the sidecar. `opencodeV2Spawn.ts` is gone |
| Spawn and kill of the PTY | Daemon since slice 3 (#731); before it, the frontend | `harness_runner/`: spawns from the stored record on first request, stops when the record goes. `useTerminalSpawn.ts` asks, attaches and detaches |
| PTY output | Replaceable sink per PTY | `pty/sink_slot.rs`. No ring buffer in the daemon (#584); with no sink attached output is dropped |
| Room and harness records | Daemon since slice 1 (#729); before it, the frontend saved wholesale | `RoomStore` (`room_store/`); clients sent mutations through `rooms_apply` (since #758 batch 5 the app sends room commands only). `db_save_rooms` and `roomsSaveScheduler.ts` are gone |
| Boot resume | Daemon since slice 3 (#731); before it, the frontend. Removed by #785 | Superseded by #785: no boot pass remains. `room_store/normalize.rs` normalises the stored records at the first fill, and `rooms_load.rs` (`RoomsLoader`) pokes the reconcile worker; see "Boot preparation removed (#785)". Until #785 it was `boot_resume.rs`: launch migration, shell claims, a legacy opencode cmd cleanup, saved under origin `daemon-boot`. `useRoomsHydrate.ts` keeps the folder and identity gates |
| Adapters (Claude JSONL, opencode SSE, Hermes) | Daemon attaches them after a spawn (slice 3); the client still attaches its own Claude and opencode event channels, teed into the daemon's phase sink, for non-phase consumers (slice 4) | `harness_runner/adapters.rs`, `terminalSpawnAdapters.ts` |
| Transition log (`harness_events`), action rows (`harness_actions`) | Daemon: action rows since slice 3, the transition log since slice 4 | `harness_phase/stream.rs`, `useHarnessActions.ts` |
| Phase machine | Daemon since slice 4 (#732); before it, the frontend. The webview mirrors it | `harness_phase/`; `phaseMirror.ts`, `harnessActivity.ts`, `subagents.ts`, `backgroundTasks.ts` |
| Mail and nudge delivery | Frontend | `useMailDelivery.ts`, `harnessInput*.ts`, xterm `term.paste()` |
| Agent API verbs | Daemon since slice 6 (#734); before it, `create_room`, `open_harness`, `close_harness` and `close_room` asked the webview (3 to 60 s timeouts). Only the design verbs and `files.dirty` still ask | `agent_api/verbs/`, `request_frontend`; see "Slice 6 as built" |
| Agent tokens | Daemon; since slice 6 also revoked per room on archive or removal | `agent_tokens` table; all revoked at `Daemon::build`, a room's at its archive (`agent_api/token_lifecycle.rs`) |

Four facts matter most.

- The phase machine is about 3,800 lines of TypeScript. Its tests are
  pure node vitest, no DOM. Nearly all its inputs are already produced
  by daemon code: L2c Claude and opencode events, the permission hook,
  PTY bytes, PTY exit and timers. The subagent and background-task
  state machines already live in `crates/skein-harness`.
- Three inputs exist only in a client: the decisive keystroke that
  clears `permission` (xterm `onKey`, plus the empty-composer read of
  the xterm buffer), focus-induced output muting, and the Hermes
  screen-phase reader (`screenPhase.ts`).
- Rust had no phase. `list_rooms`, `get_room` and `list_harnesses` asked
  the webview (request kind `harness_phases`, 3 s). No answer meant
  every phase read "unknown". Since slice 4 they read `PhaseService`.
- The agent API URL, with its ephemeral port, is baked into each
  harness env beside the token (`SKEIN_REVIEW_URL`,
  `SKEIN_REVIEW_TOKEN`, `SKEIN_ROOM_ID`, `SKEIN_HARNESS_ID`). A daemon
  restart orphans live harnesses by port as well as by token. The
  epic already says harnesses do not survive a daemon restart.

## Target

After #583 the daemon owns the records and the lifecycle. A client
renders state and sends intent.

Daemon: room and harness records, argv and ports, spawn defaults,
PtyManager and the stop decision, the adapters, the event and action
logs, the phase machine, mail and nudge delivery, the agent API, and
tokens.

Client: xterm, badges, toasts and OS notifications, the design pane,
Files buffers, and the three client-only signals.

```mermaid
flowchart LR
    subgraph D["Daemon"]
        REC["Room and harness records"]
        ARGV["Argv, ports, defaults"]
        PTY["PtyManager"]
        ADP["Adapters and logs"]
        PH["Phase machine"]
        MAIL["Mail delivery"]
        API["Agent API and tokens"]
    end
    subgraph C["Client"]
        TERM["xterm"]
        NOTE["Badges, toasts, OS notifications"]
        DES["Design pane"]
        FILES["Files buffers"]
        SIG["Client-only signals"]
    end
    C -- "mutations, intent" --> REC
    REC -- "change events" --> C
    PH -- "phase stream" --> NOTE
    SIG -- "input facts" --> PH
    PTY -- "output" --> TERM
    ARGV --> PTY
    PTY --> ADP
    ADP --> PH
    PH --> MAIL
    MAIL --> PTY
    API --> REC
    API -. "design verbs only" .-> DES
```

Figure 1: who owns what after #583. Renders section "Target"; the
text is authoritative (non-normative).

## Decisions

All four were made on 2026-11-12.

### D1. Token lifetime

**Decision.** A token lives as long as the daemon process. A room's
token is also revoked when the room is archived or closed. The revoke
at daemon start stays: PTYs die with the daemon, and a UI restart no
longer reaches it. The per-room revoke uses the existing
`revoke_agent_tokens(Some(room))`, which has no caller today. A
reopened room mints a fresh token at its next spawn.

**Reason.** It is the smallest change that keeps a surviving
harness's tools working and still bounds a leaked token.

**Rejected.**
- Daemon-life only: archived rooms' tokens would linger.
- Per-harness tokens: a schema change, and it breaks "the token is the
  room scope".
- Persisting tokens and port across a daemon restart: contradicts the
  epic's non-goal that durability comes from resume.

**Consequences.** For #584: the daemon restart path must re-spawn with
resume, which mints fresh env anyway. Archive and close must call the
per-room revoke (slice 6; as built, a store observer does it, see "Slice
6 as built").

### D2. Phase machine

**Decision.** Port the whole machine to Rust in skein-daemon. The
daemon owns the phase store, deferral, the subagent and background
registries, watchdogs and ceilings, the supervisor invariants, the
transition log, and mail and nudge delivery. Clients subscribe to a
phase stream and render badges, toasts and OS notifications.

The three client-only signals become client-to-daemon inputs:
- Decisive input. The daemon sees stdin writes itself; the client adds
  the fact "the composer was empty".
- Focus mute.
- The Hermes screen phase. It stays client-reported until #584's
  headless emulator exists. With no client attached, a screen-phase
  harness reads `unknown`. This is a known limit.

The `harness_phases` round trip is deleted.

Mitigation: port the vitest tables to Rust tests first, as the spec.
Then run the Rust machine in shadow beside the TypeScript one, logging
every divergence. Only then flip the client to the daemon's phase and
delete the TypeScript machine. (As built: see "Slice 4 as built", which
also lists the one visible change at spawn.)

**Reason.** One source of truth. Nearly all inputs are already on the
daemon side. #587 needs it there.

**Rejected.**
- Split authority: two machines must agree.
- A headless TypeScript host: a JS runtime on every daemon host.
- Deferring: fails #583's acceptance and blocks #587.

**Consequences.** The largest port in the phase, and the one that
needs the shadow run. It lands late (slice 4; as built, see "Slice 4 as
built").

### D3. Slice order

**Decision.** State first. Six child issues, in the order listed under
"Slices".

**Reason.** Every later move needs a record the daemon writes. Each
slice ships alone with no visible change in attached mode. The riskiest
port lands late, on a stable base.

**Rejected.**
- Phase machine first: its inputs would be re-plumbed twice.
- One harness kind at a time: two lifecycles side by side, and
  persistence cannot be split per kind.

**Consequences.** The first two slices touch the most frontend code
and the least new behaviour.

### D4. Verbs with no client

**Decision.** The daemon executes `create_room`, `open_harness`,
`close_harness` and `close_room` itself, over the slice 1 mutations and
the slice 3 spawn, and reads phases from its own machine. Attached
clients learn through events. `(kind, agent)` resolution uses the
daemon-side defaults from slice 2.

Only the design-pane verbs and the native screenshot need a client.
With none attached they refuse with a named code, `no_client`, distinct
from today's generic unavailable.

`close_harness` and unsaved Files buffers: unsaved text exists only in
a client. The daemon asks each attached client and refuses if any
reports dirty buffers. With no client attached there is nothing
unsaved, and it proceeds.

`activate: false` semantics stay: a verb never takes over a screen.

**Reason.** An unattended director must be able to open and close
rooms.

**Rejected.**
- Queueing until a client attaches: stalls the director.
- Refusing everything: defeats detached mode.

**Consequences.** Today's `request_frontend` kinds for these four verbs
(`create_room.resolve`, `create_room`, `open_harness.resolve`,
`open_harness`, `close_harness`, `close_room`) are retired. The design
kinds stay. (As built: see "Slice 6 as built". One new kind,
`files.dirty`, carries the unsaved-buffer question.)

## Lifecycle across a UI restart

The daemon was embedded when this was written, so steps 1 to 3 and 6 to 7
described what #583 made possible and steps 4 and 5 needed #584 to be
real. Since #800 the daemon is a separate process (skeind), so a UI
restart leaves it and its harnesses running and all seven steps are real.

```mermaid
sequenceDiagram
    participant U as Client
    participant D as Daemon
    participant H as Harness
    U->>D: 1 detach
    H->>D: 2 events and output
    D->>D: 3 track phase, deliver mail
    Note over U,D: client gone, harness runs
    U->>D: 4 attach (needs 584)
    D-->>U: 5 snapshot and current phase (needs 584)
    U->>D: 6 client-only inputs
    D-->>U: 7 change and phase events
```

Figure 2: a harness across a UI restart. Renders section "Lifecycle
across a UI restart"; the text is authoritative (non-normative).

1. The client detaches. Unmounting a terminal no longer kills the PTY;
   only an explicit `stop_harness` does (slice 3).
2. The harness keeps running. The daemon's adapters keep tailing its
   transcript or event stream and write `harness_actions` rows
   (slice 3).
3. The daemon's phase machine keeps tracking the phase, including
   deferral and watchdogs, and writes the `harness_events` transition
   log (slice 4). Mail and nudges go out through the daemon's
   PTY writer. Agent verbs keep working under D4. The token stays
   valid (D1).
4. A client attaches. This needs the socket and the event stream with
   a sequence number from #584.
5. The client gets current state: records, phase, and a terminal
   snapshot. The snapshot and ring buffer are #584.
6. The client sends its own facts: decisive input with the
   empty-composer flag, focus mute, and the Hermes screen phase.
7. The client applies daemon change events and phase events from then
   on. It renders; it decides nothing about the lifecycle.

What #583 delivers in attached mode: the same screen, with the daemon
as the author of every record, argv, port, log row and phase. What
#584 adds: a process boundary, reattach, and terminal snapshots.

## Slices

Six child issues, in this order.

1. **Per-room mutations.** The daemon owns Room and Harness records.
   Replace `db_save_rooms` / `save_all` with per-room and per-harness
   mutation commands. The client becomes a subscriber that applies
   daemon change events. Keep the #167 safety properties (quarantine,
   snapshots) and the #594 structural-versus-debounced distinction as
   a daemon concern. `save_all` remains only for migration.
2. **Argv, ports and spawn defaults.** Port `cmdForKind`, `resumeCmd`,
   `withResumeCmds`, `unarchiveRoomTransform`, `remoteArgv` and
   `validateAgent` to Rust over the Harness record. Move
   `defaultAgents` and default shell and cwd into daemon settings
   (`settings.json`), with a one-time import from the client's
   localStorage. Allocate the opencode port and own the sidecar at
   spawn. The daemon-host probes (login-shell probe, program
   resolution, agent enumeration, CLI version probe, the #565 login
   env with loopback kept in `NO_PROXY`) already live in skein-daemon.
   They are preserved, not moved: the Rust argv builder uses the
   daemon's own program resolution and agent enumeration.
3. **Daemon-initiated spawn and stop.** `ensure_running(harness)` and
   explicit `stop_harness`. The daemon attaches the L2c adapters and
   writes the `harness_actions` rows (action extraction). Boot resume
   moves to daemon start. Define the sink contract: detach does not
   kill.
4. **Phase machine in Rust.** Shadow, then flip (D2). The transition
   log (`harness_events`, written today by `useTransitionLog.ts`)
   moves with it, since it records phase transitions.
5. **Mail and nudge delivery.** The #238 / #381 gate and the
   bracketed-paste write go through the daemon's PTY writer.
6. **Client-less agent verbs and the token policy.** D4 and D1.

| Slice | Depends on |
| --- | --- |
| 1 | #582 (done) |
| 2 | 1 |
| 3 | 1, 2 |
| 4 | 3 |
| 5 | 4 |
| 6 | 1, 3, 4 |

```mermaid
flowchart LR
    S1["Slice 1: mutations"] --> S2["Slice 2: argv, ports"]
    S2 --> S3["Slice 3: spawn, stop"]
    S1 --> S3
    S3 --> S4["Slice 4: phase machine"]
    S4 --> S5["Slice 5: mail delivery"]
    S1 --> S6["Slice 6: verbs, tokens"]
    S3 --> S6
    S4 --> S6
```

Figure 3: slice dependencies. Renders section "Slices"; the text is
authoritative (non-normative).

## Slice 1 as built (#729)

(The `apply` request and the `RoomMutation` vocabulary described here were removed in #970, see "Legacy apply request and run_shell removed (#970)".)

The daemon now holds the room and harness records in memory, in
`RoomStore` (`crates/skein-daemon/src/room_store/`). That copy is the
authority. A client diffs what it has against what the daemon is known
to hold, sends the difference as mutations, and applies the change
events the daemon broadcasts as `skein://rooms-changed`. The daemon
writes sqlite one row at a time.

The 37 `setRooms` call sites in the frontend were left alone on
purpose. Nearly every shipped regression has lived in the frontend, and
rewriting 37 call sites would be the riskiest way to move the records.
The seam is the save path instead: it used to send the whole array to
`db_save_rooms`, and now it diffs (`diffRooms` in `roomMutations.ts`)
and sends mutations. The React state is unchanged.

Wire types are in `crates/skein-proto/src/room_mutations.rs`.

| Mutation | Effect |
| --- | --- |
| `createRoom` | Adds a whole room, harnesses included, at the end. Skipped as `exists` if the id is taken |
| `updateRoom` | Replaces the room-level fields. The payload's `harnesses` is ignored; the stored ones are kept |
| `removeRoom` | Removes a room. Skipped as `absent` if it is not there |
| `reorderRooms` | Listed ids take the listed order; unlisted rooms follow in their old order |
| `putHarness` | Replaces a harness by id, or appends it if new. Since #755 an existing harness keeps its stored `sessionId` and `opencodeVersion` |
| `removeHarness` | Removes a harness. Skipped as `absent` if it is not there |
| `reorderHarnesses` | Same rule as `reorderRooms`, within one room |

| Change | Meaning |
| --- | --- |
| `roomPut` | The full room after the batch (create, update or any harness change). Idempotent |
| `roomRemoved` | The room is gone |
| `roomsOrder` | The full order of all rooms after the batch |

A room-scoped mutation (`updateRoom`, `putHarness`, `removeHarness`,
`reorderHarnesses`) for a room the store does not hold is skipped as
`unknown_room`. The outcome lists skipped mutations by index. A batch
where everything was skipped emits no event.

```mermaid
sequenceDiagram
    participant A as Client A
    participant D as Daemon
    participant B as Client B
    A->>D: 1 rooms_apply (batch)
    D->>D: 2 apply in order, one lock
    D-->>B: 3 rooms-changed (origin A)
    D-->>A: 4 rooms-changed (origin A)
    A->>A: 5 ignore own echo
    B->>B: 6 rebase onto local edits
    D->>D: 7 persist dirty rows
    D-->>A: 8 outcome (skipped list)
    A->>A: 9 baseline becomes sent snapshot
```

Figure 4: a room mutation with two clients. Renders section "Slice 1
as built" and crates/skein-daemon/src/room_store/; the text is
authoritative (non-normative).

1. Client A diffs its baseline against its current rooms and sends the
   mutations in one `rooms_apply` call with its `clientId`.
2. The store applies them in order under its lock. It refuses the whole
   call if no rooms load has succeeded yet.
3. The store emits one `rooms-changed` event carrying `origin` and the
   changes. Client B receives it.
4. Client A receives the same event.
5. Client A sees `origin` equals its own `clientId` and ignores it.
6. Client B merges the changes into its React state and its baseline
   (see "The conflict rule").
7. The store persists the dirty rows. A structural batch is written
   before the call returns. Anything else is written by the debounce.
8. The call returns the outcome, listing skipped mutations.
9. Client A moves its baseline to the snapshot it sent, with any remote
   changes that arrived during the call applied on top. On failure the
   baseline stays put and the send is retried after 2 s.

Steps 3 to 7 are not strictly ordered in time. The code emits the event
before it persists; the figure follows the code.

### Where the #167 safety properties live

- **Quarantine.** `load_all` is unchanged: an unparseable row goes to
  `sessions_quarantine`, never dropped.
- **Snapshots.** The `.bak` and `.bak.1` rotation is unchanged.
- **No write before a successful load.** The store enforces it for
  every mutation, not only an empty save. `RoomStore::apply` returns an
  error until `load_rooms` has filled the store. A reload goes through
  `RoomStore::load_with`: under the store lock it persists anything
  dirty, then reads sqlite and installs the result, so a reload cannot
  overwrite a mutation that landed in between. If that persist fails, the
  reload returns before it reads.
- **Writes cannot wipe.** `Database::write_room_rows` upserts the
  touched rows, deletes the removed ids and writes the order into
  `created_at`, all in one transaction. A row nobody named is not
  touched, so a client cannot erase another client's room.

### Structural versus debounced

The client no longer has a timer or a scheduler. It sends every change
at once, and the daemon decides when to write.

Structural batches are written before `rooms_apply` returns:
`createRoom`, `removeRoom`, `reorderRooms`, `removeHarness`,
`reorderHarnesses`, a `putHarness` that adds a harness, and an
`updateRoom` or `putHarness` that changes a key field. The room key is
id, name, archived, retired, cwd, repoRoot, branch, createdBy and
closedBy. The harness key is id, kind, name, agent, cwd, remote,
sessionId and createdBy. This is the #594 list, now in `structural.rs`.

Everything else is coalesced: a 500 ms debounce, with a 2 s maximum wait
from the first unwritten change. `rooms_flush` writes at once. The
client calls it on window close, Cmd+Q, updater install and page hide,
after draining its own send.

### The conflict rule

A remote `roomPut` replaces the local room in the baseline
(`roomChanges.ts`): a field the remote room lacks is cleared, and an
equal room keeps its object identity. The React state is then merged
three-way, in `roomsRebase.ts`: per key over the union of keys, for the
room-level fields and, per harness id, for the harness fields. A local
value that differs from the baseline is an edit not yet synced. It wins,
and the next diff sends it. So a remote change to one field and an
unsynced local edit to another field of the same room or harness both
survive.

(Superseded by #759: `spawnGen` is gone, and with it
`LOCAL_ONLY_HARNESS_KEYS`. The restart generation is the daemon-owned
`restartGen`, see "Desired run state and two-way reconcile (#759)".) It was
the one Harness field the daemon did not store.

Since #755 two more harness fields are not three-way merged: `sessionId`
and `opencodeVersion` are daemon-owned (`DAEMON_OWNED_HARNESS_KEYS`).
`diffRooms` ignores them and a rebase takes the remote value, so for these
two the remote always wins. See "Daemon-owned fields (#755)".

- A room removed locally and not yet synced is not brought back by a
  remote `roomPut`.
- A room created locally and not yet synced is kept whole.
- A remote `roomsOrder` is ignored while a local reorder is pending.
- On the daemon, the skip rules never resurrect a room: a mutation for
  a removed room is skipped as `unknown_room`.

### Known limits

- No sequence number and no reattach yet. A client that misses an event
  has no way to catch up. That is #584.
- The agent API verbs (`create_room`, `open_harness`, `close_harness`,
  `close_room`) still went through the frontend until slice 6; they run
  in the daemon since #734 ("Slice 6 as built").
- `Database::save_all` survives for migration and tests only.
- The event goes out before a structural write. If that write fails,
  `rooms_apply` returns an error, the rows stay dirty and the writer
  re-arms itself (`persist_or_rearm`). A client retry of the same
  mutations is answered with an error while the write still fails, and
  with Ok only once the row is on disk.
- The client has no debounce. Each change is one small `rooms_apply`
  call. Calls never overlap, and changes made during a call collapse
  into the next one.
- A batch the daemon always rejects is retried every 2 s, with no
  backoff, as the old scheduler did.
- The client subscribes to `skein://rooms-changed` at mount, not after
  load. Events from other clients that arrive during the load are
  buffered and replayed when the loaded rooms are installed
  (`beginHydrate` / `finishHydrate`, in `roomsSync.ts` at the time, now
  `roomsProjection.ts`), so none is
  merged against an empty list. An event emitted before the listener
  has registered is not seen; the load that follows reflects it.

## Slice 2 as built (#730)

The daemon now builds every harness argv and allocates the opencode
port. The app asks for the argv, records the result and spawns what it
was given. The builders are a pure Rust port of the old frontend ones,
in `crates/skein-daemon/src/harness_argv/`:

- `mod.rs`: `cmd_for_kind`, `resolve_hermes_profile`.
- `resume.rs`: `resume_harness`, `with_resume_cmds`,
  `unarchive_room_transform`.
- `remote.rs`: `remote_argv`, `validate_remote_host`.
- `agent_check.rs`: `validate_agent`, `with_verdict`.
- `opencode_v2.rs`: `opencode_v2_argv`, `opencode_spawn_plan`,
  `is_opencode_v2`.
- `plan.rs`: `fresh_cmd`, `resume_one`, `resume_rooms`. These wrap the
  builders with port allocation and session id minting.

| Command | The app calls it | The daemon |
| --- | --- | --- |
| `harness_fresh_cmd` | A new harness, and repoint | Builds the first argv for the kind, mints a Claude session id, takes the shell for a byoh harness from its own default (until #754 it also allocated the opencode port; since then the spawn picks it) |
| ~~`harness_resume_cmd`~~ (removed by #759: a restart is the `restartHarness` room command, see "Desired run state and two-way reconcile (#759)") | Restart of one harness | Rebuilds the argv from the record in resume form, with a fresh opencode port (since #754 without one) |
| `rooms_resume_cmds` | Boot, and unarchive | Does the same for every harness of the given rooms; unarchive also clears `archived`, `retired` and `closedBy` |

`pty_spawn` changed too. It takes `agent` and `sessionId` from the
record. For an opencode harness on a v2 CLI it probes the version,
starts the sidecar, swaps in `opencode --server <url> --session <id>`
and binds the sidecar to the PTY. The result carries
`sidecarGeneration`, `opencodeVersion` and `sessionId`. The old
`opencodeV2Spawn.ts` is gone, and so are the `pick_free_port` and
`opencode_sidecar_start` and `opencode_sidecar_stop` commands.

The agent verdict moved as well. `list_harness_agents` takes an optional
`check` name and returns `verdict` (`ok`, `unknown` or `unverified`)
from the same enumeration. The TS `validateAgent` is gone. The spawn
gate, `create_room` resolution and the harness picker read the daemon's
verdict.

```mermaid
sequenceDiagram
    participant C as Client
    participant D as Daemon
    participant O as opencode
    C->>D: 1 harness_fresh_cmd
    D->>D: 2 build argv, pre-754 also allocate port
    D-->>C: 3 cmd, pre-754 also the port
    C->>D: 4 rooms_apply putHarness
    C->>D: 5 pty_spawn with agent
    D->>D: 6 probe version, v1 keeps argv
    D->>D: 7 spawn PTY
    D-->>C: 8 spawn result
    C->>D: 9 opencode_events_attach
    D->>O: 10 connect to event stream on the port
```

Figure 5: a fresh opencode harness on a v1 CLI, from asking for argv to
a running PTY with SSE attached, as slice 2 built it. Since #754 the
fresh command picks and returns no port; the port comes from the spawn
(see "Opencode port at spawn (#754)", Figure 10), so the port in steps 2,
3 and 10 is historical. The v2 differences are in step 6 to 10
below. Renders section "Slice 2 as built" and
crates/skein-daemon/src/harness_argv/; the text is authoritative
(non-normative).

1. The client sends `harness_fresh_cmd` the kind, an optional session
   id, the agent, the remote spec and the Hermes profile (no room),
   plus `newHarness`. It is true for a brand-new harness, where the
   daemon mints a Claude session id when none is given and defaults the
   Hermes profile; it is false for a repoint, where both pass through
   as given.
2. Until #754: the daemon bound a free port on `127.0.0.1` and built the
   argv with `cmd_for_kind`. Since #754 it only builds the argv and picks
   no port.
3. Until #754: it returned the argv and the port, and the client kept the
   port to attach the SSE adapter later (v1 only). Since #754 it returns
   `{cmd, sessionId, hermesProfile}` and no port; the port is picked at
   spawn and arrives as `opencodePort` in the ensure result.
4. The client records the harness through `rooms_apply`, as in slice 1.
5. The client calls `pty_spawn` with the argv, the `agent` and the
   `sessionId` of the record.
6. The daemon probes the opencode version. On an older (v1) CLI the argv
   from step 3 is used as is.
7. It spawns the PTY.
8. The result carries `sidecarGeneration`, `opencodeVersion` and
   `sessionId`. The client writes the session id back to the record
   only when one is set and differs from the stored one (the v2 path).
9. The client asks the daemon to attach the SSE adapter
   (`opencode_events_attach`).
10. The daemon connects to opencode's event stream on the port from
    step 3 (until #754; since then the port the spawn picked, reported
    as `opencodePort`).

Steps 4 and 5 may happen in either order in the code; the figure shows
the usual one.

On a v2 CLI, step 6 also starts a sidecar for the agent and session
inside `pty_spawn`, swaps in `opencode --server <url> --session <id>`
and binds the sidecar to the PTY. The result's `sidecarGeneration` is
set, and steps 9 and 10 attach by sidecar generation with no port
(`ptySpawnOutcome.ts`); the port from step 2 goes unused (until #754; since
then no port exists before the spawn). The live check exercised the v1
path.

### The merge rule

The results of `rooms_resume_cmds` (and, before #759 removed it, `harness_resume_cmd`) are merged
into the client's rooms by id (`harnessArgvApply.ts`). Only `cmd`,
`sessionId` and `shellClaim` are taken. On unarchive `archived`,
`retired` and `closedBy` are dropped as well. The reason is that the
Rust `Room` and `Harness` structs have no catch-all, so they do not
carry frontend-only fields. Replacing the room wholesale with the
daemon's copy would lose those fields. Merging by id also keeps a room
the user edited while the call was in flight.

### Defaults and the one-time import

`defaultAgents` lives in the daemon's `settings.json`
(`SpawnSettings.default_agents`; logic in
`spawn_env/default_agents.rs`). `None` means the daemon has never owned
a value.

- `default_agents_import` stores the client's legacy localStorage map
  only if the daemon has never owned one. The check and the write happen
  under the settings lock. Later calls change nothing and return what is
  stored. Blank names and keys that are not a harness kind are dropped.
- `default_agent_set` edits one kind. A blank name removes it.
- A whole-settings save never changes `defaultAgents`; only
  `default_agents_import` and `default_agent_set` write it.
- While `settings.json` is unreadable (the daemon runs on defaults in
  its degraded state), the import and the setter refuse and write
  nothing, so a corrupt file is never replaced by the automatic boot
  import.
- The client calls the import on every boot and never deletes the legacy
  key (`defaultAgentsStore.ts`, `useAppSettings.ts`).

The default shell and the default cwd were already computed by the
daemon for its own host (`default_shell_impl`, `default_cwd_impl` in
`spawn_env/lookups.rs`; `SpawnSettings.shell` is the user override). The
byoh argv now takes the shell from there, inside the daemon, instead of
receiving it from the client. Nothing for shell or cwd was ever in
localStorage, so nothing is imported for them.

### What stays with the client until slice 3

Slice 3 (#731) moved these (see "Slice 3 as built"):

- Deciding when to spawn and when to stop.
- The stale-session probes that run before the client asks for resume
  argv.
- Passing the argv it was given back into `pty_spawn`.

`buildRemoteSpec` is not in that list: the client still builds the
remote spec when it creates a `remote` harness.

A failed daemon argv call at boot shows the same retry card as a failed
rooms load. In creation, reopen and repoint it shows a message and
changes nothing.

### Known limits

- New Room creates the worktree before it asks for the argv. If
  `harness_fresh_cmd` then fails, no room is created but the worktree
  and its branch stay behind, and have to be removed by hand before the
  same branch name can be used again. Skein performs no git mutations
  beyond adding the worktree, so it does not clean this up.
- The import marker is the presence of the key. A daemon whose
  `settings.json` was written by hand with an empty map counts as
  having imported.
- Other clients are not told when a default agent changes. They see the
  new value at their next boot or settings read.
- The argv round trip ended in slice 3: `pty_spawn` is gone and the
  daemon spawns from the stored record. The client's copy of the argv is
  now only an expectation (`expectCmd`).

## Slice 3 as built (#731)

The daemon now starts and stops harnesses itself. A view no longer
spawns or kills anything. It asks the daemon to make sure a harness is
running, attaches its terminal, and detaches when it goes away. The code
is `crates/skein-daemon/src/harness_runner/`:

- `mod.rs`: `HarnessRunner` with `ensure_running`, `stop_harness`,
  `detach_view`, `detach_view_if`, `release_events` and `reconcile`.
- `gates.rs`: the refusals and `SpawnPlan::from_record`.
- `adapters.rs`: attaches the Claude, opencode and Hermes adapters.
- `record.rs`: writes the spawn result back to the record.

Three more pieces: `boot_resume.rs` (boot resume), `pty/sink_slot.rs`
(the replaceable output sink) and, in the app,
`commands/harness_runner.rs` (the three Tauri commands).

### Decisions made on 2026-11-12

- **Exit policy.** A harness that exits stays exited. The daemon starts
  nothing in its place. The post-exit shell starts only when a client
  asks: Enter sets the record's `launch` to the shell (#752; it rewrote
  `cmd` before, see "Spawn-time argv (#752)"), and the view then
  asks again with `restart`. Rejected: the daemon starts the shell, and
  the daemon restarts the harness. (Since #759 an exit at an unchanged
  record spec still stays exited, but the ask is the `restartHarness`
  intent or `runShell`, not a `restart` flag.)
- **Re-attach with no ring buffer.** The terminal starts blank, and the
  view forces a repaint by resizing the PTY one row down and back
  (`app/src/terminalRepaint.ts`). A plain shell stays blank until its
  next output. Rejected: an interim raw tail buffer in the daemon, and
  staying blank until new output arrives.
- **Spawn on first request.** (P2a wording; reversed, see the note
  below.) The daemon prepares at start and spawns a
  harness when a view or a verb first asks for it. A daemon with no
  client resumes nothing by itself. Rejected: spawn everything at daemon
  start. Startup output would be lost until #584 and the size would be a
  guessed 80x24. (Reversed by #759 under D5 of docs/skeind-p2b-design.md:
  the daemon now starts every open room's harnesses itself, at 24x80 until
  a view attaches and resizes. See "Desired run state and two-way
  reconcile (#759)".)

### The commands

| Command | Effect |
| --- | --- |
| `harness_ensure_running` | Spawns the harness from its record, or reuses its process, and attaches this view's channel as the output sink. Returns the spawn result, `started`, `exited`, `exitCode` and an `attachId` |
| `harness_detach` | Clears the output sink. With an `attachId` only if that attachment is still current. Never kills |
| `harness_stop` | Kills the process and its sidecar, detaches the adapters and forgets the harness. Idempotent. No client calls it yet |

`pty_spawn`, `pty_kill` and the never-called `db_record_harness_action`
are removed.

`ensure_running` takes `{roomId, harnessId, rows, cols, envProfile,
restart, expectCmd, expectLaunch}`. Argv, folder, kind, agent and session
id come from the stored record, never from the caller; since #752 the argv
is derived at spawn (see "Spawn-time argv (#752)"). It refuses with one of these
codes:

| Code | When |
| --- | --- |
| `unknown_harness` | No such harness in that room |
| `room_archived` | The room is archived |
| `no_pty` | The kind has no terminal (`files`, `design`) or is unknown |
| `no_cmd` | The record has no argv |
| `folder_missing` | The harness's folder, else the room's, is not a directory |
| `repo_mismatch` | The #418 identity check (`check_identity`) says the folder holds another repository. An unknown identity passes |
| `stale_record` | `expectCmd` is set and differs from the record's `cmd`, or `expectLaunch` differs from its `launch`. Checked before anything is touched |
| `spawn_failed` | The spawn itself failed |

An existing process is reused (`started: false`) unless `restart` is
true (since #759 also when the record's run spec changed, and the Tauri
command no longer takes `restart`; a stopped record is refused `stopped`).
A reused process that already exited delivers its `exit` event to
the new sink through the attach.

```mermaid
sequenceDiagram
    participant V as View
    participant D as Daemon
    participant H as Harness
    D->>D: 1 boot resume prepares records
    V->>D: 2 ensure_running
    D->>H: 3 spawn from the record
    D->>D: 4 attach adapters
    D-->>V: 5 started, output flows
    V->>D: 6 detach
    H-->>D: 7 output, dropped
    D->>D: 8 adapters write rows
    V->>D: 9 ensure_running again
    D-->>V: 10 started false, sink attached
    V->>D: 11 resize one row down, then back
    H-->>V: 12 redraw
    D->>D: 13 record removed or room archived
    D->>H: 14 stop
```

Figure 6: the harness lifecycle across a spawn, a detach, a re-attach and
a stop. Renders section "Slice 3 as built" and
crates/skein-daemon/src/harness_runner/; the text is authoritative
(non-normative).

1. At the first successful rooms load of the daemon process, boot
   preparation (removed by #785, see "Boot preparation removed (#785)") runs the launch migration per room, the shell-claim step and
   a legacy opencode `cmd` cleanup (a fresh opencode port until #754), and
   is retried until it succeeds (#753). It spawns nothing itself; since #759
   a finished load pokes the reconcile worker, which starts the open rooms'
   harnesses. (As built in #731 it also probed sessions and rewrote
   every `cmd` to resume form; #753 reduced it, see "Boot preparation
   after #753". Since #752 the spawn derives its argv itself.)
2. A view asks for the harness with `harness_ensure_running`. Before it
   does, the client drains its pending room mutations so the record is
   at the daemon.
3. The daemon checks the gates and spawns the process from the record.
4. It attaches the adapters itself (Claude JSONL tail, opencode SSE,
   Hermes actions tail).
5. The call returns with `started: true`. Output flows to the view's
   sink.
6. The view goes away and calls `harness_detach`. The process keeps
   running.
7. With no sink, output is dropped. The daemon answers a ConPTY cursor
   query itself.
8. The adapters keep writing `harness_actions` rows.
9. A new view calls `harness_ensure_running`.
10. The daemon finds the process and attaches the sink. The result has
    `started: false`.
11. The view resizes the PTY one row down, then back after 80 ms.
12. The tool redraws and the new view fills.
13. A record change removes the harness or archives its room. The room
    store tells the runner after each applied batch.
14. `reconcile` stops it without taking the spawn gate: it kills the
    process and its sidecar and detaches the adapters. An explicit
    `harness_stop` does the same, after waiting for the gate.

### Boot resume

(Superseded by #785: see "Boot preparation removed (#785)". #753 reduced
this step; see "Boot preparation after #753". The rest of this section is
the record of #731 as built.)

`BootResume::load_rooms` (`boot_resume.rs`) wraps the rooms load. At the
first successful load with at least one room in this daemon process it:

- probes each stored session id (Claude, opencode, Hermes) and clears the
  stale ones. A probe error keeps the id. An opencode v2 id is trusted
  and not probed;
- rewrites each `cmd` to resume form with a fresh opencode port (no port
  since #754), using the slice 2 builders (#752: first it runs `migrate_launch`, and the
  rewrite keeps a shell `launch`; the spawn does not depend on the
  rewritten `cmd`);
- saves the changed harnesses through `RoomStore::apply` under origin
  `daemon-boot`, then flushes. A failed flush is logged, and the
  prepared rooms are still what the client receives.

The preparation writes one info log line with the counts (rooms, `cmd`s
changed, stale sessions dropped).

A later load in the same process (a retry or a webview reload) returns
the stored rows, already prepared, and does not prepare again. A load that
starts while the preparation is running waits for it and then returns the
prepared rows (#744): the preparation holds a mutex, taken before the store
and db locks. A failed preparation is logged, the unprepared rooms are
returned and it is not retried (since #753 the next load retries it). The
frontend no longer probes at boot
and no longer calls `rooms_resume_cmds` at boot. It takes the opencode
ports from the stored `cmd` (`opencodePort.ts`; since #754 from the ensure
result, and the file is gone). `rooms_resume_cmds` remains for unarchive
(since #758 batch 2 the webview does not call it; unarchive is `UnarchiveRoom`).

### The output sink

`PtyManager::spawn_with_sink` takes an optional sink. `attach`,
`detach`, `is_alive` and `exit_code` work on a running PTY. The reader
and waiter threads write through a `SinkSlot` (`pty/sink_slot.rs`)
and never hold a sink themselves.

- Detach never kills.
- With no sink, output is dropped. The ring buffer and snapshots are
  #584.
- An exit with no sink is recorded. The next attach receives it at once.
- Each attach gets an id. `detach_if(attach_id)` clears the sink only if
  that attachment is still current, so a late detach from an old view
  cannot blank a newer one.

ConPTY withholds all child output until the host answers its `ESC[6n`
cursor query (#484). While a view is attached its xterm answers, and
`ptyInputBuffer.ts` is unchanged. While none is attached the slot
answers `ESC[1;1R` itself, and never while a live sink is attached, or
the child would see a second report as input. A sink whose channel is
dead (a view that vanished without detaching) stays attached, but it
cannot answer, so the slot answers and ConPTY output is not withheld. A
query split across two chunks is handled. `pty/sink_pty_tests.rs` spawns a real child with no
sink on Windows and shows that its output arrives once a view attaches.
The same test timed out after 20 s with no output when the answer was
disabled; that check was run by hand and is not an automated assertion.
Since #850 this holds for the stream's first query only on the raw path
on Windows; it is answered by the slot whether or not a view is
attached (see below). The rules in this paragraph still apply to later
queries.

#### Startup cursor query (#850)

ConPTY (portable-pty 0.9, `INHERIT_CURSOR`) emits `ESC[6n` at startup
and withholds all child output until the host writes a cursor report.
Before #850 the daemon answered only while no view sink was attached.
With a sink it forwarded the query and the webview's xterm answered.
Since the reconcile (#759) spawns a harness before its view exists, a
shell's view re-attached milliseconds after the spawn and got the query
before its `harness_ensure_running` call resolved. The webview dropped
xterm's buffered reply because the process was already running
(`afterEnsure` in `terminalFramesWiring.ts`). Nobody answered, and the
shell hung with an empty pane.

Now, on the raw path on Windows, the slot owns the stream's first
`ESC[6n` (`SinkSlot::with_startup_query`, `filter_startup`; enabled in
`pty/output_path.rs` under `cfg!(windows)`). It removes the query from
what any view receives and answers `ESC[1;1R` itself, exactly once,
with no sink, a live sink or a dead one. A query split across chunks is
found too: a possible start of the query at the end of a chunk is held
until the next chunk or the exit. Later queries keep the rules above.
Other OSes are unchanged, because there the first query is an
application's and needs xterm's real cursor position. Frames mode is
unchanged: its engine already answers whatever the viewers.

```mermaid
sequenceDiagram
    participant C as conhost (ConPTY)
    participant S as SinkSlot
    participant W as PTY writer
    participant V as view sink / webview
    Note over C,S: 1. spawned by the reconcile, no sink
    V->>S: 2. attach (before the query)
    C->>S: 3. ESC[6n
    S->>S: 4. strip the query from the chunk
    S->>W: 5. write ESC[1;1R
    W->>C: report reaches the PTY input
    C->>S: 6. child output
    S->>V: 7. output (no query)
```

Renders this section and `pty/sink_slot.rs`; non-normative, the text is
authoritative.

### Adapters and rows

After a spawn the daemon attaches the adapters itself. They write the
`harness_actions` rows, and since slice 4 their events feed the daemon's
phase machine. opencode
attaches by the `--port` in the stored `cmd` (since #754: the port the
spawn picked, kept in the runner's running entry), or by sidecar generation
on v2. The client still attaches its own event channels for the consumers
that are not phase (see "Slice 4 as built"). Its attach replaces the
daemon's, with the daemon's phase sink teed in. When the client detaches (`claude_events_detach` and the
opencode one), the app calls `release_events`: the runner puts its own
adapter back if it still has the harness and the process is alive, and
detaches otherwise (also when the process has exited). The
transition log `harness_events` is written by the daemon since slice 4.

### Stops

(Since #759 reconcile also starts; see "Desired run state and two-way
reconcile (#759)". The text below is the stop half.)

Stops follow the records. `RoomStore::observe` calls
`HarnessRunner::reconcile` after every applied batch, with the store lock
released. A harness whose record is gone, or whose room is archived, is
stopped. `harness_stop` is the explicit way. An unmount stops nothing.

`ensure_running`, the public `stop_harness` and `release_events` take one
gate per harness, so calls for the same harness run one at a time. A stop
that arrives while the harness is still starting waits, then stops what
was started. `reconcile` takes no gate, because a spawn's own record
write-back re-enters the observer on the thread that holds it, and the
observer must not wait for a spawn. It reads the current records
(`store.rooms()`), not the batch it was handed, so observers that run out
of order reach the same answer. After a spawn, `ensure_running` looks the
record up again and stops the process if the harness was removed or
archived meanwhile, which covers what `reconcile` could not see yet.

### Client side

- `harnessEnsure.ts` drains the pending room mutations, calls
  `harness_ensure_running` with `expectCmd`, and retries a bounded number
  of times (4 attempts) on `stale_record` and `unknown_harness`.
- (Superseded by #759.) `harnessMounts.ts` used to set `restart` when the
  mount key changed in this webview (`restartFor`, `commitMount`). The
  ensure call now carries no restart flag; the mount key is id,
  `restartGen` and launch mode, see "Desired run state and two-way
  reconcile (#759)".
- `useTerminalSpawn.ts` detaches on unmount. Since slice 4 it sends no
  phase input for a re-attached harness: the mirror already holds the
  daemon's record.
- `terminalRepaint.ts`: a cancelled repaint sends the restoring resize at
  once, so the PTY is never left one row short.
- `useRoomsHydrate.ts` mounts the rows as the daemon returns them.

### Known limits

- The agent verdict check before a spawn is still client-side
  (`terminalSpawnAgent.ts`, calling `list_harness_agents`).
- Output written while no view is attached is lost until #584.
- An unbound Hermes session capture stays client-side. The daemon tails
  Hermes actions only when the session id is already bound and the status
  hooks work. The `hermes_work` poller is the daemon's since slice 4.
- No agent API verb reached `ensure_running` until slice 6: `create_room`
  and `open_harness` now call it, when no client is attached to mount
  the harness ("Slice 6 as built").
- `release_events` re-attaches an opencode v1 adapter with the port of
  the spawn-time argv. After an opencode restarted from the post-exit
  shell (#517) was re-pointed by the client, a client letting go leaves
  the daemon's adapter on the old port until the next attach.
- A pending permission state is not carried across a re-attach. It moves
  with the phase machine (#732).

### What stays with the client

- `buildRemoteSpec`, when a `remote` harness is created.
- The agent verdict check before a spawn.
- The phase machine and `harness_events` (#732).
- The Hermes work poller and unbound Hermes session capture.

### Live verification

On 2026-11-12 an isolated dev instance on Windows was driven over CDP.
These passed:

- spawn of claude (with and without `--agent`), opencode, shell and
  files harnesses;
- tab and room switches with unchanged child PIDs;
- a webview reload re-attaching to the same PIDs (a plain shell also
  showed its earlier screen, because ConPTY redraws on the resize);
- closing a tab;
- Restart harness with `claude --resume`;
- the post-exit shell: nothing started for more than 10 s, Enter started
  a shell;
- archive and reopen;
- app restart with resume of the same session ids.

Not covered: macOS and Linux, Hermes, opencode v2, remote harnesses.

Observed, not a result of this slice: the Activity card read "0 events"
after a restart while `harness_actions` held rows (#740).

## Spawn-time argv (#752)

(The launch table below names boot preparation and `migrate_launch`, both
removed by #785: the first fill now normalises records, see "Boot
preparation removed (#785)".)

Since #752 the argv is derived when the harness spawns, not read from the
stored `cmd`. `spawn_argv` (`harness_argv/spawn.rs`, pure) takes the
record's `launch`, `kind`, `session_id` and `agent`, plus a session-exists
probe that `ensure_running` runs at spawn. The stored `cmd` text no longer
decides resume versus fresh or shell versus tool, so a stale `cmd` cannot
resume a conversation that is gone.

```mermaid
flowchart TD
    A["ensure_running"] --> B["gates: lookup, expectCmd and expectLaunch, existing process"]
    B --> C["SpawnPlan::from_record, probe injected"]
    C --> D{"launch is shell?"}
    D -->|yes| E["argv = the shell argv"]
    D -->|no| F{"kind"}
    F -->|Claude| G{"transcript exists?"}
    G -->|yes| H["claude --resume sid"]
    G -->|no or no id| I["claude --session-id sid, minted if none"]
    F -->|Hermes| J{"session exists?"}
    F -->|opencode| P["pick a free port, just before the argv (#754)"]
    P --> J
    J -->|yes| K["resume this session"]
    J -->|no| L["fresh, never --continue"]
    F -->|"shell, remote, other"| M["remote argv or the stored cmd"]
    E --> N["spawn PTY"]
    H --> N
    I --> N
    K --> N
    L --> N
    M --> N
    N --> O["write back session id if minted, dropped or changed"]
```

Figure 7: how `ensure_running` turns a record into an argv. Renders this
section and crates/skein-daemon/src/harness_argv/spawn.rs; the text is
authoritative (non-normative).

1. The gates run first. `expectCmd` and the new `expectLaunch` are
   compared with the record and a mismatch is `stale_record`.
2. `SpawnPlan::from_record` calls `spawn_argv` with the probe. The probe
   runs at most once and only for a non-blank session id of a Claude,
   opencode or Hermes harness (opencode v2 excepted: its stored id is
   trusted, #679).
   Since #754, an opencode harness in tool mode gets a free port picked
   right before `spawn_argv` and `--port <p> --hostname 127.0.0.1` is added
   to the argv (see "Opencode port at spawn (#754)"). The pick comes after
   the gates and after the reuse of a running process, so one spawn picks
   once. The figure draws it before the session check; in the code it is
   one step ahead of `spawn_argv`, whatever the probe says.
3. The argv is spawned. Claude with no id mints one. opencode and Hermes
   with no live session start fresh.
4. The minted or dropped session id is written back to the record. Since
   #755 that is one field-level edit under the store lock, and only if
   the stored id still equals what the spawn read (see "Daemon-owned
   fields (#755)").

Who writes `launch` (`{"mode":"tool"}` or `{"mode":"shell","argv":[..]}`;
absent means the kind's own tool):

| Event | Effect on `launch` |
| --- | --- |
| Enter on an exited pane (`withShellLaunch`, `harnessCreation.ts`) | Sets shell; `cmd` is left alone |
| Restart harness (`back_to_tool`, `plan.rs`) | Clears it: back to the tool |
| Boot preparation (#753, #745), unarchive | Clear a shell launch of a non-running tool harness |
| A live shell claim (#517; boot preparation, #753) | Clears it, the claimed session resumes |
| `migrate_launch` (`launch.rs`, first in boot preparation) | Infers shell once for old records whose `cmd[0]` is not the kind's program |

`cmd` is still stored. The client writes it on create and
unarchive (not on restart since #759), and boot preparation writes it only to reduce it to the program
when a shell claim goes back to its tool, and (since #754) to strip legacy
opencode arguments. Since #754 it never carries an opencode port: the
stored opencode `cmd` is `opencode` plus `--session <id>` and `--agent <x>`
when there are such. It is the argv for kinds that do not resume, and
feeds the `expectCmd` staleness check. (Before #754 it carried the
`--port`, and `stored_opencode_port` in `gates.rs` read it back.)

Two facts from the live check on 2026-11-13, both fixed by #753 on the same
day (see "Boot preparation after #753"):

- Boot resume dropped a Claude session id that had no transcript and
  minted a new one, so a never-prompted Claude harness got a new id on
  each app start. Boot preparation no longer touches session ids.
- Boot resume wrote `--continue` into an opencode harness's STORED `cmd`
  when no session id was known, though the spawned argv never carried it.
  Boot preparation writes no `--continue` now, and since #754
  `resume_harness` does not either; boot strips one a legacy `cmd` still
  holds. The spawn never passes it.

User decisions, 2026-11-13: Enter-for-shell is a launch mode, not a
rewritten `cmd`; Restart harness returns a post-exit shell to its tool.
The 2026-11-13 rule that boot and unarchive keep a post-exit shell
(#745 part 1) was reversed on 2026-12-10: they now return it to its tool
(#745).

Seams for the follow-ups: #754 shipped: the port is picked at spawn and
`stored_opencode_port` is gone (see "Opencode port at spawn (#754)").
Removing the stored `cmd` and the `expectCmd` check is left (#756; #753
reduced boot preparation but did not remove it). #755 shipped the
field-level write path and made `sessionId` daemon-owned, but `cmd` is
still stored and client-written; see "Daemon-owned fields (#755)".

## Boot preparation after #753

(Superseded by #785: the whole pass described here is gone, see "Boot
preparation removed (#785)". This section is the record of #753 as built.)

#753 reduced the once-per-process preparation that "Boot resume" above
recorded as built in #731. `BootResume::load_rooms` still wraps every
rooms load and holds a mutex across the load and the preparation, so a
concurrent load waits and then reads prepared rows (#744). The lock order
is unchanged. The preparation is now only this:

1. `migrate_launch` runs once per room, over all its harnesses, running or
   not, and fills `Harness.launch` for records older than #752.
2. The shell claim (#517, #520), Claude and opencode only. A shell-mode
   harness whose `shellClaim.sessionId` is non-blank, equals `sessionId`
   and names a session that still exists goes back to its tool: `launch`
   and the claim are cleared and `cmd` is reduced to the program. This is
   the only probe boot still runs, and a probe error counts as existing. A
   claim that is not live is removed. Since #745 (2026-12-10) a
   non-running harness in shell mode then also has `launch` cleared, so it
   returns to its tool whatever its claim said; see "Exited, post-exit
   shell and restart (#745, #768)". A Claude harness in tool mode just
   loses a leftover claim.
3. Since #754, a cleanup that picks nothing. #753 gave each opencode
   harness in tool mode a fresh free port here and stored `cmd` as
   `opencode --port <p> --hostname 127.0.0.1`. Now, for each opencode
   harness in tool mode (archived rooms included),
   `strip_legacy_opencode_args` removes `--port`, `--hostname` (both the
   `X v` and the `X=v` form) and `--continue` from a legacy stored `cmd`.
   It is idempotent (nothing to strip, nothing written), and goes through
   the same plan and apply path with the same stale and busy rules. The
   spawn picks the port itself and adds `--session` and `--agent` from the
   record.

It no longer probes and drops stale session ids (the spawn does that and
writes the id back), mints Claude session ids, rewrites Claude, Hermes or
remote `cmd`s to resume form, or writes `--continue`. A never-prompted
Claude harness therefore keeps its session id across restarts.

The preparation counts as done only after it succeeded on a load that
returned at least one room, so an empty load does not mark it done. A
failure (since #754 only the store refusing the write; boot picks no port)
is logged, that load returns the unprepared rooms, and the next load tries
again. A retry skips every harness that is running, checked through the
runner, so a live process's record is never rewritten. The changes are
saved through `RoomStore::apply` under origin `daemon-boot` as
whole-harness `PutHarness` mutations, then flushed (since #755 they are
field-level edits instead, see "Daemon-owned fields (#755)"). Unarchive
still runs `rooms_resume_cmds`. (As #753 shipped, the frontend read the
opencode ports from the stored `cmd` with `opencodePort.ts`; since #754 it
reads the port from the ensure result and that file is gone.)

Decision, 2026-11-13: full removal was deferred because the port and the
claim have no spawn-time home yet. #755 replaced the whole-harness writes
with field-level ones (shipped). #754 (shipped) moved the port out of the
stored `cmd` to the runner at spawn, so what remains in boot preparation is
`migrate_launch`, the claim step and the legacy cleanup.

Known limits:

- The running check asks whether the runner holds an entry for the
  harness, so a harness whose process exited but whose entry is still
  there is also skipped by a retry.
- The running check and the write are not atomic. A harness that spawns
  between a retry's snapshot and its `RoomStore::apply` can have its
  record overwritten by the snapshot: a new port in `cmd` while the
  process is on the old one (#753 only; since #754 boot writes no port),
  and a session id the spawn just wrote back lost. A retry only happens after an empty first load or a failed
  preparation, so this is rare, and it is the whole-harness-write class
  that #755 removes. Since #755 this limit is closed: the check and the
  write both happen under the store lock, and a stale plan is skipped.
  What is left is the first limit above, and a leftover entry still reads
  as busy.
- A pane that mounted before a retry holds the old `cmd` as `expectCmd`,
  so its first ensure after the retry can be refused as `stale_record`
  until the client applies the `daemon-boot` change.

```mermaid
flowchart TD
    A["load_rooms: take the barrier"] --> B["load rooms"]
    B --> C{"already done?"}
    C -->|yes| R1["return the rows"]
    C -->|no| D{"any rooms?"}
    D -->|no| R2["return the rows, not done"]
    D -->|yes| E["per room: migrate_launch over all its harnesses"]
    E --> F{"per harness: running?"}
    F -->|yes| G["skip this harness"]
    F -->|no| H["claim step, Claude and opencode"]
    H --> I["legacy cleanup: strip --port, --hostname, --continue, opencode in tool mode (#754)"]
    G --> L
    I --> L["apply under daemon-boot, per harness under the store lock (#755), then flush"]
    L --> M{"store refused?"}
    M -->|yes| K["log, return unprepared rows, not done"]
    M -->|no| N["mark done"]
    N --> O["return the prepared rows"]
```

Figure 8: one rooms load through boot preparation. Renders this section
and crates/skein-daemon/src/boot_resume.rs; the text is authoritative
(non-normative).

### Exited, post-exit shell and restart (#745, #768)

A tool harness (Claude, opencode, Hermes: the kinds with `pty` and
`resume`) is in one of three states. In `ToolRunning` its tool runs. In
`Exited` the process ended, for example after `/exit`, and the daemon
starts nothing by itself (#731). In `PostExitShell` the user pressed Enter
on the exited pane, and the webview wrote `Harness.launch =
{mode:"shell", argv}`. `cmd` and `sessionId` are left alone (#752).

- Restart harness is the `RestartHarness` intent (#759). It clears
  `launch` and `shellClaim`, bumps `restartGen` and sets running. It is
  allowed from a waiting or idle tool, from an exited harness and from a
  post-exit shell, and in all three it returns to the tool. The gate is
  `canRestart` in `app/src/harnessRestart.ts`. Since #768 it passes phase
  `exited` for every kind with `pty` and `resume`; before, only an
  opencode v2 harness with a session did (#676). On a waiting or idle
  harness, held mail or an unsent draft still refuse a restart. On an
  exited harness neither does: no composer exists, so there is no unsent
  text to lose and nothing mail could be pasted into.
- The spawn derives the argv from the record (`harness_argv/spawn.rs`).
  Claude gets `--resume <sid>` when the session probe finds the
  transcript, and `--session-id <sid>` (a fresh conversation) otherwise.
  opencode needs a session, and the restart is refused without one.
- (Since #785 the daemon-start half is the first-fill normalisation in
  `room_store/normalize.rs`, not boot preparation; see "Boot preparation
  removed (#785)". The rule and its result are the same.)
  A harness left in post-exit-shell mode comes back as its tool at daemon
  start and at room unarchive (#745, user decision 2026-12-10, replacing
  the 2026-11-13 rule that boot and unarchive keep the shell). Boot
  preparation (`crates/skein-daemon/src/boot_resume.rs`) clears `launch` and
  `shellClaim` for a tool harness that is not running and whose launch is
  a shell. A live shell claim still goes back to its tool with the claimed
  session, as before. A running harness is never touched, and a plain
  `shell` harness is unaffected. The reason is that the old shell died
  with the daemon, and the tab is labelled as its tool. Closing only the
  app window changes nothing, because the PTYs live in skeind (#800).
- A harness that is `Exited` when the daemon starts is started like any
  other wanted harness: the applied map is empty, so `start_wanted`
  (`harness_runner/desired.rs`) starts every non-archived PTY harness
  whose record wants it running.
- Enter for a shell while the daemon runs is unchanged. When the post-exit
  shell itself exits, the harness reads exited and keeps its shell launch,
  so Enter starts the shell again and Restart harness returns to the tool.

```mermaid
stateDiagram-v2
    [*] --> ToolRunning
    ToolRunning --> Exited : process exits
    Exited --> PostExitShell : Enter, launch = shell
    PostExitShell --> Exited : shell process exits
    ToolRunning --> ToolRunning : Restart harness, launch cleared, restartGen+1
    Exited --> ToolRunning : Restart harness, launch cleared, restartGen+1
    PostExitShell --> ToolRunning : Restart harness, launch cleared, restartGen+1
    PostExitShell --> ToolRunning : daemon start or unarchive
    Exited --> ToolRunning : daemon start
```

Figure 8b: the states of a tool harness and what moves it between them.
Renders this subsection, `app/src/harnessRestart.ts` and
`crates/skein-daemon/src/boot_resume.rs`; the text is
authoritative (non-normative).

## Daemon-owned fields (#755)

(The `apply` request and `keep_daemon_owned` described here were removed in #970, see "Legacy apply request and run_shell removed (#970)".)

(Boot preparation, its plan and the `daemon-boot` origin below were removed
by #785; see "Boot preparation removed (#785)". The field-level edit path
and the ownership table still stand.)

Before #755 the daemon wrote a harness record by sending a whole-harness
`PutHarness` through `apply`, and so did the client. Two writers that each
send the whole record overwrite each other's fields: a boot write could
lose a session id the spawn had just recorded, and a stale client put
could revert one. #755 gives the store a field-level edit path and makes
two fields the daemon's alone.

`RoomStore::edit_harnesses` and `RoomStore::edit_harness`
(`room_store/edit.rs`) run a closure per harness under the store lock. The
closure changes only the fields it means to. Everything after it is what
`apply` does for a changed `PutHarness`: dirty marking, a structural
persist when a key field changed, one `rooms-changed` event carrying the
origin, and the observers. A closure that changes nothing emits nothing.
No daemon code builds a whole-harness `PutHarness` any more.

The daemon-owned fields are `sessionId` and `opencodeVersion`. In `apply`
(`keep_daemon_owned`), a client `PutHarness` for an existing harness keeps
the stored values of both. A new harness, and a new room, are taken as
sent. On the client, `DAEMON_OWNED_HARNESS_KEYS` (`roomMutations.ts`)
makes `diffRooms` ignore them and makes a rebase (`roomsRebase.ts`) take
the daemon's value.

```mermaid
flowchart TD
    A["client: rooms_apply, PutHarness"] --> E["apply: keep sessionId and opencodeVersion"]
    B["client: harness_session_report"] --> F["report_session: capture, replace, clear"]
    C["runner: write-back after a spawn"] --> G["edit_harness"]
    D["boot preparation: plan applied per harness"] --> H["edit_harnesses"]
    F --> G
    E --> S["the store lock"]
    G --> S
    H --> S
    S --> P["dirty rows, structural persist"]
    S --> V["one rooms-changed event, origin says who"]
    V --> X["every client: rebase, daemon value wins for the two fields"]
```

Figure 9: the write paths into a harness record after #755. Renders this
section and crates/skein-daemon/src/room_store/{edit,apply}.rs; the text
is authoritative (non-normative).

1. The client sends a `PutHarness` through `rooms_apply`. For an existing
   harness the two owned fields are replaced by the stored values before
   the put is written.
2. The client reports a session id it observed through
   `harness_session_report`. It becomes one `edit_harness` call.
3. The runner records the spawn outcome with one `edit_harness` call.
4. Boot preparation applies its plan with one `edit_harnesses` call.
5. All four meet at the store lock, one writer at a time.
6. Dirty rows are written, at once for a structural change (`sessionId`
   is in the harness key, so a changed session id is one) and debounced
   otherwise.
7. One event goes out. Every client, the sender too for the report, sees
   the daemon's value arrive and the daemon's value wins.

### Who writes what

(Since #785 the "boot" entries in this table are the first-fill
normalisation in `room_store/normalize.rs`: it writes `launch`, `shellClaim`
and `cmd` on the first fill only, with no edit and no `daemon-boot` origin.
See "Boot preparation removed (#785)".)

| Field | Written by | How |
| --- | --- | --- |
| `sessionId` | The runner, after a spawn | `edit_harness`, origin `daemon-runner`; only if the stored id still equals what the spawn read, else the newer id is kept (logged) |
| `sessionId` | The client, for what it observed | `harness_session_report`, origin `daemon-session`; modes below |
| `opencodeVersion` | The runner, at each opencode spawn | Same edit; the probed version, or none to clear a stale one |
| `launch` | The daemon (client-written until #758) | `StartShell`, `RestartHarness`, the ensure `run_shell`, unarchive, boot (`migrate_launch` and a live shell claim, by edit) |
| `shellClaim` | The daemon (client-written until #758) | `SetShellClaim` / `ReleaseShellClaim` (#520's follow), `StartShell`, `RestartHarness`, unarchive. Boot: settles or clears it, by edit |
| `cmd` | The client; boot preparation | Client: `PutHarness` on create, unarchive (superseded by #759: a restart no longer writes it, `RestartHarness` leaves `cmd` alone). Boot: the program-only reduction after a live shell claim and, since #754, the legacy opencode argument strip, by edit (#753 wrote a fresh opencode `--port` here) |

The `harness_session_report` command (`commands/harness_runner.rs`, over
`HarnessRunner::report_session`, logic in `harness_runner/record.rs`)
takes a room id, a harness id and a report with a `mode`:

- `capture`: first writer wins. It sets the id only when the record has
  none, or a blank one.
- `replace`: authoritative. The conversation moved to this id (Claude's
  hook, opencode's follow of its TUI, a post-exit-shell claim).
- `clear`: the stored id no longer applies (a repointed folder).

A blank id is ignored. It returns `true` when the record changed and
`false` for an unknown harness or no change. Nothing is applied locally:
the client's copy changes when `skein://rooms-changed` arrives, one round
trip later (`harnessSessionReport.ts`, `useHarnessWriteBacks.ts`). A
failed report is logged and not retried. The ensure-result write-backs of
the session id and the opencode version, and the restart and unarchive
writes of the session id, are gone from the client: the spawn derives and
records them.

### Boot preparation as edits

(Removed by #785; see "Boot preparation removed (#785)".)

The plan is still computed outside the lock, from the snapshot the load
returned (`boot_resume/plan.rs`, `BootPlan`). It is applied under the
store lock, per harness, by `edit_harnesses` under origin `daemon-boot`.
For each harness, on the record as stored now, in this order:

- The launch migration is applied whenever the stored `launch`, `cmd` and
  `shellClaim` (what `migrate_launch` inferred it from) all still equal the
  snapshot's, even for a stale or busy harness (so a legacy shell-mode
  record whose spawn wrote a session id in between still gets its
  `launch`). A client restart that rewrote `cmd` or removed the claim is
  not migrated over.
- Stale: `shellClaim`, `cmd` or `sessionId` differs from the snapshot, or
  `launch` had already changed. Nothing more is written, the plan is
  skipped (the harness counts as stale even if it got its migration).
- Busy: the runner has an entry, or the harness's spawn gate is held
  (`HarnessRunner::is_busy`). Only the `launch` migration is written.
- Otherwise `launch`, `shellClaim` and `cmd` are written.

It never writes another field, `sessionId` least of all. The preparation
logs how many harnesses went each way. The earlier non-atomic running
check is gone, because the check now runs under the lock.

### Lock order

(The boot barrier was removed by #785; see "Boot preparation removed
(#785)".)

The boot barrier comes first, then the store lock. Inside an edit the
runner's `entries` and gate map are taken briefly, through `is_busy`,
which only try-locks a spawn gate and never waits for one. The runner
calls the store while holding a per-harness gate, but never while holding
`entries` or the gate map. So the order has no cycle: an edit under the
store lock never waits for a gate, and a gate holder never waits on
`entries` while calling the store. An edit closure must not call back into
the store and must not block.

### Known limits

- (Narrowed by #758 batch 1, see "Thin client G, batch 1".) Only `cmd` is
  still client-written through `PutHarness`; `launch` and `shellClaim` are
  daemon-owned. A stale client put can still overwrite a daemon write to
  `cmd`, such as the boot's cleanup. The boot's stale check protects the
  other direction only. #754 took the port out of `cmd` (it was the boot's
  fresh port in #755's own time); #756 added intent commands with a
  revision (see "Intent commands and a per-room revision (#756)").
- The window between a session report and its `rooms-changed` event is
  narrowed by `app/src/reportedSessions.ts`: the client's capture/follow
  decisions and the claimed-session set use a reported id until the
  record catches up, the daemon refuses it, or 2 s after the daemon
  accepted it. What is still possible: a report that fails is logged and
  not retried, so that observation is lost until the next event.
- The shell claim and the session id it names are two writes, a put and
  a report. They are briefly inconsistent, and a failed report leaves a
  claim whose session id does not match, which boot preparation just
  drops.
- A busy check that sees an exited process's leftover runner entry still
  skips the harness (unchanged from #753).
- Restarting a Claude harness that has no transcript yet writes a stored
  `cmd` whose `--session-id` differs from the record's `sessionId` (seen
  in the live check on 2026-11-13): the resume builder mints an id for
  the `cmd` text, and the client no longer copies it into `sessionId`.
  The spawn derives its argv from `sessionId`, never from the stored
  `cmd`, so the process uses the record's id. It ends when the stored
  `cmd` goes (#756 and after). Since #754 the resume builder mints no
  port; the `--session-id` mismatch for Claude is unchanged.

### Seams for the follow-ups

- #754 (C) shipped: the opencode port moved out of `cmd` to the spawn, and
  boot's port step became the legacy cleanup (see "Opencode port at spawn
  (#754)").
- #756 (E) shipped: intent commands and a per-room revision (see "Intent
  commands and a per-room revision (#756)"). The edit path got the same
  revision bump, and `RestartHarness` and the ensure `run_shell` option
  are the launch writes.
- #758 (G) builds on the same edit path; batch 1 is shipped (see "Thin
  client G, batch 1").
- `harness_session_report` is the first intent-shaped command: the client
  says what it saw, the daemon decides what the record becomes.

## Opencode port at spawn (#754)

(Boot preparation's legacy cleanup named below is, since #785, part of the
first-fill normalisation; see "Boot preparation removed (#785)".)

An opencode v1 harness in tool mode needs a `--port`, because the daemon's
SSE adapter and the post-exit shell follow find its event stream by that
port. Until #754 the port was allocated by the argv builders and by boot
preparation and then stored in `cmd`, where the frontend parsed it back
(`opencodePort.ts`). Since #754 the port belongs to the spawn: it is picked
when the process is started and reported in the spawn result.

```mermaid
flowchart TD
    A["ensure_running"] --> B["gates: lookup, expectCmd and expectLaunch"]
    B --> C{"process already running?"}
    C -->|yes| R["return the running entry, with its stored port"]
    C -->|no| D["SpawnPlan::from_record: cmd, folder, identity gates"]
    D --> E{"opencode in tool mode?"}
    E -->|no| G["spawn_argv, no port"]
    E -->|yes| F["PortPicker: pick_free_port"]
    F -->|ok| H["spawn_argv adds --port and --hostname"]
    F -->|"failed: warn"| I["spawn_argv, no --port, no telemetry"]
    H --> S["spawn PTY, v1 or v2 sidecar"]
    G --> S
    I --> S
    S --> T["result: PtySpawnResult.opencodePort, none for a v2 sidecar"]
    T --> U["runner entry keeps the port"]
    T --> V["daemon SSE adapter attach reads it"]
    T --> W["client: EnsureResult.opencodePort, adapter attach"]
```

Figure 10: where the opencode port comes from and who reads it. Renders
this section and crates/skein-daemon/src/harness_runner/gates.rs; the text
is authoritative (non-normative).

1. `ensure_running` runs the gates. A running process is reused and
   nothing is picked, so a re-ensure returns the port the process was
   started with.
2. `SpawnPlan::from_record` runs its own gates (a stored argv, the folder,
   repository identity). Then, if `wants_port` holds (kind opencode, launch
   not a shell), it calls the injectable `PortPicker` (default
   `pick_free_port`) once, right before `spawn_argv`. A failed pick is
   logged at warn and the harness spawns without `--port`, so without
   telemetry; it does not fail the spawn.
3. `spawn_argv` adds `--port <p> --hostname 127.0.0.1` for the picked port.
4. The spawn result carries it as `PtySpawnResult.opencode_port` (JSON
   `opencodePort`). It is none when the spawn went the v2 sidecar way
   (`reported_port`), which runs on the sidecar's own port.
5. The runner's running entry keeps the port, so a later ensure of the same
   process returns the same one. The daemon's own SSE adapter attach reads
   it from there.

Who reads the port: the daemon's adapter attach (from the running entry);
the client's adapter attach (`EnsureResult.opencodePort`, through
`ptySpawnOutcome.ts`, `terminalEnsureApply.ts`, `useTerminalSpawn.ts` and
`terminalSpawnAdapters.ts`). Nothing parses a port from a `cmd` any more:
`stored_opencode_port` (`gates.rs`) and `opencode_port_from_cmd`
(`boot_resume.rs`) are deleted, and so are `app/src/opencodePort.ts` and
the `opencodePorts` map in `useRoomsStore.ts` with its prop chain. The
#517 post-exit-shell follow still takes its port from the process scan, and
`Harness.shellClaim.port` is still recorded and never reused. Restart no
longer refuses an opencode harness for a missing port.

The stored-argv builders (`cmd_for_kind`, `resume_harness`,
`with_resume_cmds`, `unarchive_room_transform`, and `fresh_cmd`,
`resume_one`, `resume_rooms` in `plan.rs`) pick no port and never write
`--port`, `--hostname` or `--continue`. A stored opencode `cmd` is
`opencode`, plus `--session <id>` when there is one and `--agent <x>` when
set. Their outputs lost the port fields (`FreshCmdOutput.opencodePort`, the
port in `ResumeOneOutput`, `ResumeRoomsOutput.ports`). Boot preparation's
third step is the cleanup described in "Boot preparation after #753".

Decision, 2026-11-13: the port is deliberately not a stored or
daemon-owned record field. It belongs to a live process; a persisted one is
stale after every restart and would need a boot step to clear it, which is
the problem this change removes. Any client that ensures a running harness
gets the port from the result.

Known limits:

- The pick binds a socket and drops it, as `pick_free_port` always did.
  The gap before opencode binds its own is now only the spawn itself:
  small, not zero. A lost race shows as a harness with no telemetry.
- After a #517 re-point from the post-exit shell the daemon's running entry
  still holds the spawn-time port (pre-existing; see
  `harness_runner/events.rs`).
- `cmd` is still client-written; `launch` and `shellClaim` are not since #758.
- A busy legacy harness keeps its old `cmd` text, with the old `--port`,
  until its next process start. That is harmless, since nothing reads a
  port from it and the spawn builds its argv from the record.

Seams for the follow-ups: #756 removes the stored `cmd` and the
`expectCmd` check; with the port gone from it, the only reason left to
store an opencode `cmd` at all is the legacy shape the cleanup removes.

## Intent commands and a per-room revision (#756)

(The `apply` request and `run_shell` described here were removed in #970, see "Legacy apply request and run_shell removed (#970)".)

`RoomMutation` (slice 1) says what a record should look like: a whole room,
a whole harness. Two clients that each send the whole record overwrite each
other's fields, and every rule about what a change means (what archiving
clears, which harness becomes active when one closes) lived in TypeScript,
so a second client or the daemon itself had to copy it. #756 adds the other
shape: a `RoomCommand` says what the caller means, and the daemon works out
the record. It also gives every room a revision, which a field patch uses to
refuse a write made against stale data.

The wire types are in `crates/skein-proto/src/room_commands.rs`
(`RoomCommand`, `ClosedByRef`, `RoomsExecuteOutcome`). The logic is
`room_store/commands.rs` (`execute_one`) and `RoomStore::execute`
(`room_store/mod.rs`). `execute` and `apply` share one batch loop,
`run_batch`: commands run in order under the store lock, a refused one is
reported by index and the rest still run, and the batch ends with one
`rooms-changed` event, a structural persist or a debounce, and the
observers. The store must have loaded, as for `apply`.

```mermaid
flowchart TD
    A["client: rooms_apply, legacy"] --> S["the store lock"]
    B["client: rooms_execute, commands"] --> S
    C["four agent verbs: execute_all"] --> S
    D["runner, boot, session report: edits"] --> S
    E["ensure with run_shell"] --> D
    S --> R["revision +1 per touched room"]
    R --> P["persist rows"]
    R --> V["one rooms-changed event"]
    V --> X["every client: skip own echo, rebase"]
```

Figure 15: the write paths into the room store after #756. Renders this
section and crates/skein-daemon/src/room_store/{mod,commands,apply,edit}.rs;
the text is authoritative (non-normative).

1. The webview still sends whole-record mutations through `rooms_apply`.
2. `rooms_execute` takes a batch of commands. No webview code calls it yet.
3. The four agent verbs send commands through `execute_all`.
4. The runner write-back, boot preparation (until #785) and the session report write
   field-level edits (`edit_harness`, `edit_harnesses`). Ensure with
   `run_shell` is one such edit, made by the runner.
5. All of them meet at the store lock.
6. Each room the batch or call touched gets its revision raised by one,
   before the room is cloned into the change.
7. Rows are persisted (at once for a structural change, debounced
   otherwise) and one event goes out, carrying the new revision.
8. Every client applies it; the sender skips its own echo.

### The commands

An unknown room is refused as `unknown_room` by every command that names
one (all but `CreateRoom` and `ReorderRooms`).

| Command | What it changes | Refused as |
| --- | --- | --- |
| `CreateRoom` | Appends a whole room with its harnesses. The revision in the payload is ignored | `exists` |
| `RenameRoom` | `name` | none |
| `ArchiveRoom` | `archived` = the daemon's clock (epoch ms, read once per batch); `closedBy` = the given `{roomId, harnessId?}` with `at` the same ms, or cleared when none is given | `already_archived` |
| `UnarchiveRoom` | Clears `archived`, `retired` and `closedBy` | `not_archived` |
| `ReorderRooms` | Room order; named ids first in the given order, unknown ids ignored, the rest keep their relative order after them | none |
| `AddHarness` | Appends a harness; `activate` also sets `activeHarnessId` | `exists` (the id is used by a harness in any room) |
| `CloseHarness` | Removes the harness; if it was active, the first remaining one becomes active, or `""` | `absent` |
| `RestartHarness` | Clears `launch` and `shellClaim` (the record half of Restart harness) | `unknown_harness` |
| `SetHarnessAgent` | `agent`; none means the tool's own default; takes effect at the next spawn | `unknown_harness` |
| `ReorderHarnesses` | Harness order in the room, same rule as `ReorderRooms` | none |
| `StartShell` (#758) | `launch` = shell with `argv`, clears `shellClaim`, bumps `restartGen`, resets `desiredRun`; always a change | `invalid_argv`, `invalid_kind` (structured, or a kind with no PTY), `unknown_harness` |
| `SetShellClaim` (#758) | `shellClaim` and the harness `sessionId` in one write; none when both already equal | `not_in_shell`, `invalid_session_id` (blank), `unknown_harness` |
| `ReleaseShellClaim` (#758) | Clears `shellClaim`, keeps `sessionId` | `unknown_harness` |
| `DeleteRoom` (#758) | Removes an archived room, as the `RemoveRoom` mutation does | `not_archived` |
| `SetRoomRetired` (#758) | `retired` = the daemon's clock (kept if already retired), or cleared | `not_archived` (when retiring) |
| `RepointRoom` (#758) | `cwd` and `repoRoot` (always replaced, none clears it), and `repoIdentity` when given; harnesses whose `cwd` was the old room `cwd` follow and return to their tool (`launch`, `shellClaim` cleared; session ids kept) | none |
| `RenameHarness` (#758) | Harness `name` | `unknown_harness` |
| `SetActiveHarness` (#758) | `activeHarnessId`; none when already active | `unknown_harness` |
| `PatchRoom` | Room-level fields by key, see below | `owned_field`, `stale_revision`, `invalid_patch` |
| `PatchHarness` | One harness's fields by key | `owned_field`, `unknown_harness`, `stale_revision`, `invalid_patch` |

A command that leaves the room JSON-identical (a rename to the same name,
a restart of a harness with no launch or claim) touches nothing: no bump,
no event. (Superseded by #759 for `RestartHarness`: it always bumps
`restartGen`, so it is always a change, with a bump and an event; see
"Desired run state and two-way reconcile (#759)".)

### Patches

`PatchRoom` and `PatchHarness` carry `fields`, a map of top-level camelCase
keys, and an `expectedRevision`. Each key replaces that key of the
serialized record; a JSON `null` removes the key, which clears an optional
field. The result must parse back into a `Room` or `Harness`; if it does
not, or if a key is not a field of the record, the patch is refused as
`invalid_patch` and nothing changes. Keys the
patch may not set make the whole patch `owned_field`: for a room `id`,
`harnesses` and `revision`, for a harness `id`, `kind`, `sessionId` and
`opencodeVersion` (the daemon's, #755; a running process must not disagree
with its record about the kind). An empty `fields` map is a no-op,
not a refusal.

The checks run in this order: the room exists, the owned keys, for a
harness patch that the harness exists, the revision, then the merge. A
revision that is not the room's current one is `stale_revision`: the patch
is refused, not merged, even if the fields it names were not the ones that
changed. The current revision is the one the batch started with, because
the bump happens after the batch, so two patches in one batch that name the
same revision both pass.

### The revision

`Room.revision` is a `u64`, `#[serde(default)]`, so old blobs read as 0. It
is stored in the room's row.

- The store bumps it by one for each room a write touched, once per batch
  or call: `apply`, `execute` and `edit_harness(es)` all do. The bump is
  under the lock, before the room is cloned into the `RoomPut`, so the
  event and the persisted row carry the new value. A command or an edit
  that changes nothing bumps nothing (a legacy mutation is the exception,
  see the known limits).
- No client can set it. A legacy `UpdateRoom` keeps the stored value. A new
  room, by `CreateRoom` through `apply` or `execute`, starts from 0 whatever
  the payload says, so it is at 1 after the batch that created it. Loading
  keeps what the rows carry.
- It is not part of the structural key: a bump alone does not force an
  immediate persist.
- `RoomsExecuteOutcome.revisions` lists the new revision of every room the
  batch touched. A client uses it to know that the event for its own batch
  carries nothing it lacks, so it can skip its own echo.

Intents carry no revision. A rename, an archive or an agent change is a
field-level write, so two clients sending different intents for one room
both land and neither is refused. The test is
`two_clients_editing_different_fields_both_land` (`room_store/tests/revision.rs`);
the patch and command cases are in `tests/commands.rs` and `tests/patches.rs`.
Only a patch, which replaces a field's value on the strength of what the
caller last read, needs the revision.

### The first users

The four agent verbs write through `execute_all`
(`agent_api/verbs/close_apply.rs`), one batch each, origin `daemon-agent`:
`create_room` sends `CreateRoom`, `open_harness` sends `AddHarness`,
`close_harness` sends `CloseHarness` and `close_room` sends `ArchiveRoom`
with the `closedBy` of its caller. A refused command is a `not_found`
refusal of the verb, never a success. The store now stamps the archive time
from its own clock; the verb no longer reads one.

`rooms_execute` (`app/src-tauri/src/commands/rooms.rs`) hands a batch to
`RoomStore::execute` and returns the outcome. It is registered in
`lib.rs`. The webview calls it for `RestartHarness` and, since #758 batch 1,
for `StartShell`, `SetShellClaim` and `ReleaseShellClaim`; its other writes
still go through `rooms_apply`. (Since #758 batch 2 it also sends the room
lifecycle commands, see that section. Since batch 3 it sends `AddHarness`,
`CloseHarness`, `RenameHarness`, `ReorderHarnesses` and `PatchHarness` too;
`activeHarnessId`, attention, pending notifications and todos still go
through `rooms_apply`.)

### Run shell as an ensure option

"Press Enter for shell" was a client `PutHarness` that set `launch` and
cleared `shellClaim`, then an ensure. `EnsureRequest.run_shell`
(`Option<Vec<String>>`, wire name `runShell`;
`harness_runner/run_shell.rs`) asks for both in one call. Under the
harness's spawn gate, the runner makes one field-level edit (origin
`daemon-runner`) that sets `launch = Shell { argv }` and clears
`shellClaim`. `cmd` and `sessionId` are not written. The request then
proceeds as a restart whatever `restart` says: a running process is stopped
and the shell is spawned.

- `expect_cmd` is still checked, before anything is written, and a
  mismatch is `stale_record`.
- `expect_launch` is not checked with `run_shell`: the launch the caller
  expects is the one it asks for.
- An empty argv is refused as `empty_shell_argv` (`Refusal::EmptyShellArgv`).
- A refused request writes nothing. Before the edit, the runner builds the
  spawn plan on a copy of the record as it would be after the switch, so
  `folder_missing`, `repo_mismatch` and `no_cmd` are found first. A spawn
  that fails after the plan was accepted (the OS could not start the
  process) is not a refusal and leaves the record in shell mode, as a
  failed tool spawn leaves its record.

### Client side in this step

Only `revision`. `DAEMON_OWNED_ROOM_KEYS` (`roomMutations.ts`) makes
`diffRooms` ignore it, and the rebase (`roomsRebase.ts`) takes the daemon's
value. `Room.revision` is optional in `types.ts`. Nothing else changed in
the webview.

### Known limits

- The webview still sends whole-record `RoomMutation`s through
  `rooms_apply`, so the lost-update windows the #755 section lists remain
  until #758 moves it onto the commands.
- A legacy `UpdateRoom`, `PutHarness` or `ReorderHarnesses` counts as a
  touch even when it changes nothing, as it did before #756, so it bumps
  the revision and a patch built just before it is refused as
  `stale_revision` for no real change. It ends with the legacy path (#758).
- A room removed and created again under the same id starts at revision 1
  again, so a patch held from the old room could pass the check.
- `RoomsChanged` has no sequence number, so a client cannot tell that it
  missed an event or that two arrived out of order (#757).
- (Closed by #759.) `RestartHarness` was the record half only. It now
  bumps `restartGen`, and the runner restarts the process once.
- A client's own copy of `revision` lags, because it skips its own echo and
  learns the value only from the outcome or the next event. A patch built
  from a lagging copy is refused as `stale_revision`.
- `UnarchiveRoom` through the command clears the three fields and does not
  run the resume rewrite (`rooms_resume_cmds`). It does not need to for
  correctness, since the spawn derives its argv from the record (#752).

### Seams for the follow-ups

- #757 adds a sequence number to `RoomsChanged`; the revision is per room
  and does not replace it.
- #758 moves the webview onto `rooms_execute` and removes the whole-record
  path from it; its patches carry `expectedRevision`, taken from the
  outcome and the events.
- (Done in #759.) A restart generation makes `RestartHarness` and the
  process restart one intent.
- Boot preparation still writes `launch`, `shellClaim` and `cmd` by edit.
  The follow-up that removes that can rely on `RestartHarness` and
  `run_shell` for the launch writes. (Done in #785: see "Boot preparation
  removed (#785)".)

## Thin client G, batch 1 (#758, #775): launch and shell claim

(The `apply` request and `run_shell` described here were removed in #970, see "Legacy apply request and run_shell removed (#970)".)

`Harness.launch` and `Harness.shellClaim` moved from the webview to the
daemon. `PROTO_VERSION` is 10 (eight new room commands, the table above; 11 since #947).

- `PatchHarness` refuses both (`owned_field`). A client `PutHarness` for an
  existing harness keeps the stored values; a new harness starts with no
  claim (its `launch` is kept, since a record born in a shell launch is a
  creation choice).
- The writers: `StartShell` (Enter on an exited pane; the webview no longer
  writes `launch`), `SetShellClaim` and `ReleaseShellClaim` (the #517
  follow), `RestartHarness`, `SetHarnessFrontEnd`, the ensure `run_shell`,
  boot preparation (since #785: the first-fill normalisation) and unarchive.
- `shellClaim` is in the structural key, so a claim change is written at
  once. #775 gap 2 (`release_events` reading a stale claim after a debounced
  save) is closed by that.
- Unarchive: the daemon returns claude, opencode and hermes harnesses left in
  a shell launch to their tool (clears `launch` and the claim, resets `cmd`
  to the bare program, keeps `sessionId`), in the `UnarchiveRoom` command and
  in the legacy `UpdateRoom` path alike, because the client's write-back can
  no longer clear them.
- #775 gap 1: "Reattach telemetry" (menu, palette, the action) needs
  `canReattachTelemetry`: a Claude transcript tail and a harness that runs
  its tool.
- Still client-written through `rooms_apply`: `cmd` (at create and unarchive)
  and everything else in the room and harness records. `DeleteRoom`,
  `SetRoomRetired`, `RepointRoom`, `RenameHarness` and `SetActiveHarness`
  exist but have no client caller yet; they are for batches 2 to 5.
  (Since batch 2: the room lifecycle is on commands, `DeleteRoom`,
  `SetRoomRetired` and `RepointRoom` have callers, and unarchive no longer
  writes `cmd`. `RenameHarness` and `SetActiveHarness` still have none. Batch 3 gave `RenameHarness` a caller.)

Figure: the room-write path for this domain, before and after. Renders the
text above; the text is authoritative. The Before path shown (`diffRooms`,
`rooms_apply`) was removed in batch 5.

```mermaid
flowchart TD
    subgraph Before
        A1[webview setRooms] --> A2[diffRooms]
        A2 --> A3["rooms_apply PutHarness, debounced"]
        A3 --> A4[RoomStore]
        A4 -. "daemon may read a stale claim" .-> A5[runner]
    end
    subgraph After
        B1[webview Enter or claim follow] --> B2["rooms_execute StartShell, SetShellClaim, ReleaseShellClaim"]
        B2 --> B3["RoomStore, written at once"]
        B3 --> B4[rooms-changed]
        B4 --> B5[webview mirror]
    end
```

1. Before: every edit went through the whole-record diff and was debounced,
   so the runner could act on a claim the webview had already changed.
2. After: the webview states an intent, the daemon applies it under the
   store lock and the webview only mirrors the result.
3. The other domains still used the Before path until batches 2 to 5. The
   Before side (`diffRooms`, `rooms_apply`) was removed in batch 5.

Known limits after batch 1, both decided with the user on 2026-12-15:

- Repoint still runs on the legacy path. Its local drop of `launch` is
  ignored now, so a repointed harness that was in its post-exit shell
  returns to its tool only through the `RestartHarness` the repoint
  sends. When the identity check reads mismatch, or that restart fails,
  it stays in the shell until Restart harness. Batch 2 moves repoint
  onto `RepointRoom`, which returns moved harnesses to their tool itself.
  (Closed by batch 2.)
- The client half of #932 is unused: nothing calls `requestShellRespawn`
  or `needsShellRespawn`, so `runShell` is never sent on an ensure
  (`shellRespawn.ts`, `takeShellRespawn` in `useTerminalSpawn.ts`,
  `runShell` in `harnessEnsure.ts`). Batch 5 removed it.

## Thin client G, batch 2 (#758): room lifecycle

The webview's room-lifecycle actions no longer write `rooms` locally. Each
sends a room command through `rooms_execute`, and the state follows
`skein://rooms-changed`. The webview is a pure projection here, with no
optimistic echo (decided with the user on 2026-12-15). `PROTO_VERSION` stays
10; the only new surface is the read-only Tauri command `rooms_list`.

| Action | Command | Client file |
| --- | --- | --- |
| Rename room | `RenameRoom` | `useHarnessActions.ts` |
| Reorder rooms | `ReorderRooms`, the full id order from the pure `reorderedRooms` (`roomReorder.ts`) | `useRoomStripNav.ts` |
| Create room | `CreateRoom`, awaited before the room becomes active | `useHarnessCreation.ts` |
| Close room | `ArchiveRoom` | `useRoomsArchive.ts` |
| Reopen room | `UnarchiveRoom` | `useRoomsArchive.ts` |
| Delete forever | `DeleteRoom` (one batch for many rooms) | `useRoomsArchive.ts` |
| Undo delete, restore | `CreateRoom` with the archived record | `useRoomsArchive.ts` |
| Retire, unretire | `SetRoomRetired` | `useRoomsArchive.ts` |
| Pick another folder | Session clear (`harness_session_report`) first, then one batch: `RepointRoom` plus a `RestartHarness` per PTY harness, unless the identity check reads mismatch | `useRoomsRepoIdentity.ts` |
| "It's the same repo" | `PatchRoom` of `repoIdentity` | `useRoomsRepoIdentity.ts` |
| Retire a mismatched room | `ArchiveRoom` and `SetRoomRetired` in one batch | `useRoomsRepoIdentity.ts` |
| Repo metadata backfill (`syncRepoMeta`) | `PatchRoom` with `repoRoot` and/or `repoIdentity`, chosen by the pure `repoMetaFields` | `useRoomsHydrate.ts`, `repoIdentity.ts` |

The builders and `request*` helpers are in `roomLifecycleCommands.ts`.

### Patches and the revision

`patchRoom` (`roomPatch.ts`) sends `expectedRevision` from the client's own
copy of the room. That copy only updates from foreign events, so it lags
after the client's own legacy `rooms_apply`. On `stale_revision` the client
reads the current revision through `rooms_list` (the existing `rooms` `list`
daemon request, no wire change) and retries. There are three attempts in
total; any other refusal throws. A room that is gone ends the patch quietly.

### Unarchive without the client rewrite

The client no longer calls `rooms_resume_cmds`, `applyResumedRoom`
(`harnessArgvApply.ts` is deleted) or `dropUnwrittenSessions`. They are not
needed:

- The spawn derives the argv from the record and probes the session then
  (#752). A Claude id with no transcript spawns `--session-id`, not
  `--resume`.
- The stored `cmd` is not read for claude, opencode and hermes.
- `sessionId` is daemon-owned (#755), so the client's drop never reached the
  daemon.
- `UnarchiveRoom` returns a shell-mode harness to its tool.

The Rust `rooms_resume_cmds` command still exists. The webview does not call
it.

### Repoint gap closed

Batch 1 left a gap: a repointed shell-mode harness stayed in the shell when
the identity check read mismatch or the restart failed. `RepointRoom` now
returns a moved harness to its tool itself (`return_to_tool`, for the
harnesses whose `cwd` was the room's old `cwd`). The command also replaces
`repoRoot` with what it carries, so an absent value clears it. The client
sends `repoRoot` only when it has one, so in `pickMissingFolder` a picked
folder that is not a repo yields no root, the key is absent and the daemon
clears `repoRoot` (as the old local code did, which dropped the key). Only a
FAILED `git_inspect_folder` keeps the old root.

### Known limits

- There is no optimistic echo. A rename, a reorder drag or a close shows
  after the event. An overlay is added only if it feels laggy in live use.
- A command's reply and its event reach the webview in no fixed order, so
  callers do not read `rooms` state after the await.
- After create, the active room id can name a room that is not in state for
  a moment.
- Restore through `CreateRoom` resets the daemon-owned run fields of each
  harness: `desiredRun`, `restartGen`, `frontEnd` and `shellClaim`
  (`clear_daemon_owned`), and the room `revision` is reset, as for any new room. The
  `launch` field is kept.
- (Gone in batch 5, with the sync.) A narrow race in the legacy sync remained
  after this batch. If a legacy
  `rooms_apply` is in flight when a command's event arrives, the next diff
  can send the old value back once (`roomsSync.ts`). Commands drain the sync
  first, which makes it rare.
- Still on the legacy path: harness lifecycle and view-like fields (batches
  3 and 4), the hydrate installs, and `cmd` at harness create. (Batch 3
  moved the harness lifecycle and `cmd`; see the next section.)
- Reopening treats a `not_archived` refusal as "already open" and just
  focuses the room.

Figure: the room-lifecycle write path after batch 2. Renders the text above;
the text is authoritative. The legacy sync nodes (`drain legacy sync`,
`roomsSync rebase`, `legacy rooms_apply`) were removed in batch 5.

```mermaid
flowchart TD
    A["webview action: rename, reorder, create, archive, reopen, delete, retire, repoint"] --> B["roomLifecycleCommands.ts and roomPatch.ts"]
    B --> C["executeRoomCommands: drain legacy sync, serialised"]
    C --> D[rooms_execute]
    D --> E["RoomStore under the lock"]
    E --> F[rooms-changed]
    F --> G["roomsSync rebase, foreign origin"]
    G --> H[rooms state]
    E -. "stale_revision on a patch" .-> I[rooms_list]
    I --> J["retry, three attempts in total"]
    J --> D
    L["legacy rooms_apply, batches 3 to 5"] -.-> E
```

1. The webview action calls a builder or `request*` helper, or `patchRoom`.
2. `executeRoomCommands` drains the legacy sync and sends one batch at a time.
3. `rooms_execute` hands the batch to the `RoomStore`, which applies it under
   its lock and broadcasts `rooms-changed`.
4. `roomsSync` rebases the event onto the client's state; that is the only
   write to `rooms` for these actions.
5. A patch refused as `stale_revision` reads the revision through
   `rooms_list` and goes round again, up to three attempts.
6. The legacy `rooms_apply` path still reaches the store for the fields that
   have not moved (dashed).

## Thin client G, batch 3 (#758): harness lifecycle

The webview's harness-lifecycle writes no longer touch `rooms` locally. Each
sends a room command through `rooms_execute`, and the state follows
`skein://rooms-changed`, with no optimistic echo (as in batch 2).
`PROTO_VERSION` stays 10 and the daemon did not change.

| Action | Command | Client file |
| --- | --- | --- |
| Add harness (picker, Mod+E Files toggle, open in Files or Design) | `AddHarness` with `activate: true` | `useHarnessCreation.ts` (`createHarnessInRoom`) |
| Close harness | `CloseHarness` | `useHarnessActions.ts` |
| Reorder tabs by drag | `ReorderHarnesses`, the full id order from the pure `reorderedHarnessIds` (`harnessReorder.ts`) | `useRoomStripNav.ts` |
| Rename harness | `RenameHarness` | `useHarnessActions.ts` |
| Env profile of a harness | `PatchHarness` of `envProfile` | `useHarnessEnvProfile.ts` |
| Env profile renamed in Settings (#619) | One `PatchHarness` of `envProfile` per affected harness, one after another; the list comes from `harnessProfileRenames` (`envProfiles.ts`) | `useRenameHarnessProfiles.ts` |
| Design entry, design device | `PatchHarness` of `designEntry` or `designDevice` | `useHarnessActions.ts` |

The builders and `request*` helpers are in `harnessLifecycleCommands.ts`,
sent through `executeRoomCommands` (`roomCommands.ts`). `patchHarness`
(`roomPatch.ts`) has the contract of `patchRoom`: `expectedRevision` is the
room's, taken from the client's copy; on `stale_revision` it reads the
current revision through `rooms_list` and retries, three attempts in total.
A JSON `null` removes a key, which is how "follow the global profile" and
"no design device" are sent.

### Close and the active harness

The store-level `CloseHarness` does not refuse a room's last harness (the
agent verb checks that itself), so the webview keeps its guard and sends
nothing for a room with one harness. The #185 confirm for unsaved Files
buffers is unchanged and runs before the command. The client forgets the
harness's Claude version and reported session only after the command
succeeded. The daemon moves `activeHarnessId` only when the closed harness
was the active one (to the first remaining). The old local code always jumped
to the first harness, so closing a background tab no longer changes the
active one.

### Waiting for the record after add

`rooms_execute` answers with revisions only, and the event that carries the
new record is not ordered against that reply. Callers of `createHarnessInRoom`
use the new id at once (switch to it, open a file in it, start the opencode
capture), so after the command succeeds the function waits until the record
is in the rooms state (`waitForHarness`, polling every 25 ms, 3 s at most).
On timeout it warns and returns `undefined`, as for a failed creation. A
refused command is reported through `reportCreationFailure`: an argv failure
as before, anything else as a console warning.

### The `cmd` field

The webview no longer writes `Harness.cmd` through `PutHarness`. It sends
`cmd` once, inside the new record of `AddHarness` or `CreateRoom`, with the
value the daemon's `harness_fresh_cmd` returned, and never afterwards.
Reopen (batch 2) and every later change leave it alone.

It cannot be dropped from new records yet:

- `SpawnPlan::from_record` (`harness_runner/gates.rs`) refuses a PTY record
  without a non-empty `cmd` as `no_cmd`.
- Shell and copilot kinds use the stored value as their argv
  (`harness_argv/spawn.rs`).
- `in_shell_mode` (`agent_api/phase_tap.rs`) reads a claude record without
  `cmd` as shell mode.

### Known limits

- There is no optimistic echo. A new tab, a close, a reorder or a rename
  shows after the event. An overlay is added only if it feels laggy in live
  use.
- A command's reply and its event reach the webview in no fixed order. The
  bounded wait covers add; other callers do not read `rooms` state after the
  await.
- If the added record does not appear within 3 s, `createHarnessInRoom`
  returns `undefined` although the daemon may have added the harness. The
  harness then shows up on the event, but the caller's follow-up (a file
  open, the opencode capture) did not run.
- Several env-profile patches from one Settings rename are separate batches.
  One refusal is logged and does not stop the rest.
- The legacy `rooms_apply` sync still carries `activeHarnessId`, attention,
  `pendingNotifications` and todos (batch 4 moved them to commands, see
  "Thin client G, batch 4"). The same narrow race as in
  batch 2 applies to them. Batch 5 removed `roomMutations`, `roomsSync` and
  `roomsRebase` (`roomChanges` stays, as the event applier).
- `cmd` is still part of the new record (see above). Decided: it stays
  client-supplied on the new record only for now; full daemon ownership is a
  later step.
- Decided: closing a tab that is not the active one leaves the active tab
  alone, because the daemon moves the active harness only when the closed one
  was active.
- Close race, guarded on the client. After the user closes a harness and the
  command is in flight, a local change to it (usually a `pendingNotifications`
  bump) makes the legacy sync send a `putHarness`. If that reaches the daemon
  after the close, `PutHarness` on an unknown id adds the harness back and the
  client never learns. `closingHarnesses.ts` holds the ids the client asked to
  close; `closeHarness` marks one before sending the command and unmarks it if
  the command fails. `roomsSync.ts` drops the harness mutations for marked ids
  where it turns a diff into the mutations it sends, keeps the old version of
  such a harness in its baseline (so an edit dropped before a failed close
  still syncs later) and forgets an id once the harness has left the rooms
  state. No daemon change. It went away with the legacy sync in batch 5: the
  client no longer sends whole records, so there is nothing to guard.
- Left for batch 4 (done there, see "The empty pane"): a local
  `activeHarnessId` switch to a harness that is being or has been closed (for
  example a toast click) can leave the room's active harness pointing at a
  missing harness and an empty pane. `SetActiveHarness`, which refuses unknown
  ids, fixes it.
- The Tauri command `rooms_resume_cmds` is removed from `app/src-tauri`; the
  daemon request variant stays. The failed-reopen toast no longer words its
  message in terms of argv.

Figure: the harness-lifecycle write path after batch 3. Renders the text
above; the text is authoritative. The legacy sync nodes shown were removed in
batch 5.

```mermaid
flowchart TD
    A["webview action: add, close, reorder, rename, env profile, design entry or device"] --> B["harnessLifecycleCommands.ts, or patchHarness in roomPatch.ts"]
    B --> C["executeRoomCommands: drain legacy sync, serialised"]
    C --> D[rooms_execute]
    D --> E["RoomStore under the lock"]
    E --> F[rooms-changed]
    F --> G["roomsSync rebase, foreign origin"]
    G --> H[rooms state]
    H --> W["waitForHarness, after add only"]
    E -. "stale_revision on a patch" .-> I[rooms_list]
    I --> J["retry, three attempts in total"]
    J --> D
    L["legacy rooms_apply: activeHarnessId, attention, notifications, todos"] -.-> E
```

1. The webview action calls a builder or `request*` helper, or `patchHarness`.
   Close checks the last-harness guard and the unsaved-buffer confirm first.
2. `executeRoomCommands` drains the legacy sync and sends one batch at a time.
3. `rooms_execute` hands the batch to the `RoomStore`, which applies it under
   its lock and broadcasts `rooms-changed`.
4. `roomsSync` rebases the event onto the client's state; that is the only
   write to `rooms` for these actions.
5. After an add, `createHarnessInRoom` waits (bounded) until step 4 has put
   the record in state, then goes on.
6. A patch refused as `stale_revision` reads the revision through
   `rooms_list` and goes round again, up to three attempts.
7. The legacy `rooms_apply` path still reaches the store for the fields that
   have not moved (dashed). Batch 3's own text; batch 5 removed `roomsSync`,
   `rooms_apply` and the drain, so the dashed path and the "drain legacy sync"
   step no longer exist.

### Live checks

- Add a harness of each kind (claude, opencode, hermes, shell, files, design,
  remote): the tab appears, becomes active, and the PTY spawns.
- Close a harness, a Files harness with unsaved buffers (the confirm still
  shows; cancel keeps it) and the last harness of a room (nothing happens).
  Close a background tab: the active one stays.
- Reorder tabs by drag, before and after a neighbour, and reload to see the
  order persist.
- Rename a harness.
- Switch a harness's env profile, then rename a profile in Settings: every
  harness that overrode it follows, archived rooms too.
- Change a design harness's entry and device (including clearing the device),
  then reload.
- Restart a harness (and one reopened from an archived room) and check it
  gets the right argv.
- Open a file in Files and a prototype in Design from elsewhere (open-in-Files,
  open-in-Design): the harness is created, becomes active and receives the file.

## Thin client G, batch 4 (#758): view fields

The webview's writes of four view fields no longer touch `rooms` locally.
Each sends a room command through `rooms_execute`, and the state follows
`skein://rooms-changed`, with no optimistic echo (as in batches 2 and 3).
Batch 4 does not change `PROTO_VERSION` and adds no command or field to the
wire, and the daemon did not change; one Rust test was added (`room_store/tests/intents.rs`,
`set_active_harness_refuses_a_harness_that_was_closed`).

| Action | Command | Client file |
| --- | --- | --- |
| Switch the active harness (tab click, shortcut, palette, status bar, toast click, Mod+E Files toggle) | `SetActiveHarness` | `useHarnessActions.ts` (`switchHarnessInRoom`), `harnessLifecycleCommands.ts` (`switchActiveHarness`, `requestSetActiveHarness`) |
| Badge set on a turn end or an API error | `PatchHarness` of `pendingNotifications` = 1 | `useTransitionNotifications.ts`, `useApiErrorToasts.ts` |
| Badge cleared when the harness is viewed, or on window focus | `PatchHarness` of `pendingNotifications` = 0 | `useHarnessNotifications.ts`, `useWindowFocusPermission.ts` |
| Room attention mark cleared when the room is opened | `PatchRoom` of `attention` = null | `useHarnessNotifications.ts` |
| Room todos (add, tick, note, remove) | `PatchRoom` of `todos`, the whole list | `todos/useTodos.ts`, `todos/todoWrites.ts` |

### Active harness

`switchHarnessInRoom` calls `switchActiveHarness`, which skips the send when
the room's effective active harness already is the target and otherwise sends
`SetActiveHarness` through `requestSetActiveHarness`. The Files toggle in
`useHarnessCreation.ts` (Mod+E, and back) goes through the same function.
The active harness changes when `rooms-changed` arrives.

**Requested-harness memory** (`requestedActiveHarness.ts`). State still shows
the old harness for a beat after a switch, so code that decides from "the
active harness" would read the past: A to B and back to A before the event
would skip the second send (state says A) and the daemon would end on B, and
two quick Mod+Tab presses would both step from the same harness. The module
remembers, per room, the harness id most recently requested and when, as
send-side intent only. It is never rendered and never merged into `rooms`.
`effectiveActive(room, now)` is the requested id while it is pending, else
`room.activeHarnessId`. `switchActiveHarness`, `cycleHarness`
(`useKeyboardShortcuts.ts`, via `cycleTarget`), `cycleAlertedHarness` and the
Files toggle read it. An entry ends in three ways, checked lazily on read: the
room's state shows the requested id; the command is refused or fails (cleared
only if it still is the remembered one, so an old refusal does not end a newer
request); or 3 s pass (another client may have moved the harness).

### The empty pane

In batch 3 a local switch to a harness being closed could leave the room
pointing at a missing harness. The daemon now refuses `SetActiveHarness` for
a harness that is closing or closed as `unknown_harness`. The client logs the
refusal as a warning and state does not change, so a toast click for a harness
that was just closed leaves the room on the tab it had.

### Badge and attention

`Harness.pendingNotifications` is 0 or 1. The pure decision is `pendingPatch`
(`harnessNotifyLogic.ts`): it returns the patch, or null when the state
already is at the target (set: already 1; clear: already 0 or absent) or the
harness is gone. `attentionClearPatch` (`roomAttention.ts`) does the same for
`Room.attention`. The senders are in `viewFieldWrites.ts` (`writePending`,
`writeAttentionClear`): they send through `patchHarness` and `patchRoom`
(`roomPatch.ts`, so the `stale_revision` retry applies) and only when the
state differs. A refusal as `unknown_harness` or `unknown_room` is logged at
debug level and is otherwise quiet: a mark on something that is gone is not
needed. Other refusals are warnings. The client never sets `attention`; the
daemon does, when an agent creates a room.

**A jump does not clear the old harness's badge.** `jumpToHarness` switches
the room at once, but the room's active harness changes only on the event, so
for a moment the active room is the new one while the displayed harness is
that room's old one, which the user never saw. The on-view effect
(`useHarnessNotifications.ts`, and the window-focus clear) therefore asks
`shouldClearDisplayedBadge` (`requestedActiveHarness.ts`) and does not clear
while a different harness is pending as requested for that room. When the
event arrives the displayed id changes, the effect runs again and clears the
right harness. If the request is refused, the memory is cleared and
`switchHarnessInRoom` clears the badge of the harness the room really shows
(the effect's deps do not change by themselves). `Room.attention` is cleared
as before: the user did open the room.

**The re-check at expiry.** The skip above has one hole: if the pending entry
just expires (another client moved the active harness, or the event was lost),
nothing re-runs the effect and the displayed harness would keep its badge while
the user looks at it. When the effect skips for that reason it schedules one
`setTimeout` at the entry's expiry (`recheckDelay`, `scheduleRecheck`,
cancelled on the effect's cleanup). The timer re-reads the state and clears the
then-displayed harness if `shouldClearOnRecheck` allows it: its room is still
the active one and no other harness is pending as requested. The window-focus
clear has no timer of its own: a focus edge is momentary, and the on-view
effect's timer covers the same room and harness.

**Badge set in flight.** `viewFieldWrites.ts` keeps one entry per harness id,
`{ promise, startedAt }`, from the send. The entry is live until the rooms
state shows the harness's `pendingNotifications` >= 1, or 3 s have passed
since `startedAt` (the same constant as the requested-harness memory), or the
patch fails or is refused, whichever comes first; both state and age are
checked lazily on read, so no entry outlives 3 s even if the patch never
settles. Settling alone does not end it: the reply can come before the event,
and the entry then still covers that window. A set for a harness with a live
entry is skipped (a burst of turn ends sends one patch), and the coalesce check
in `useTransitionNotifications.ts` counts a live entry as pending
(`pendingSetInFlight`). A clear asked while an entry is live waits for its
promise, but no longer than the entry's remaining life, then ends the entry and
is sent even if the state still reads 0 (`pendingPatch`'s `force`); otherwise a
refocus in that window would leave the badge on a viewed harness.

### Todos

`createTodoWriter` (`todos/todoWrites.ts`) sends the room's whole new list as
`PatchRoom` of `todos`. Writes to one room run through a serial queue, for
this reason: a patch carries the whole list and there is no echo, so a second
quick write would start from the same stale state list and overwrite the
first. The `stale_revision` retry does not help, because it resends the same
fields.

Each queued step computes its list from the latest known one, sends it, and
then waits (25 ms poll, 3 s at most) until the rooms state shows the sent
list. The comparison (the wait and the no-op check) ignores key order
(`deepEqual`, now in `roomsWire.ts`; it lived in `roomMutations.ts` until batch 5), because the daemon stores todos as JSON
values with sorted keys and the list comes back reordered; a plain
`JSON.stringify` comparison never matched and every write waited the full 3 s.
On timeout the step warns and the sent list is carried to the next
queued step as its base. A refused patch drops only its own step and warns,
naming the room. `peek` gives
the list as it will be once the queue has run; `add` uses it for its
synchronous duplicate check, so two identical adds in one tick yield one todo.
When a step fails, `peek` is recomputed from the real base plus the steps still
queued, so the failed step leaves no trace and a re-add is sent.
Removing the last todo sends `[]`. Global todos are not touched
(`useGlobalTodos`).

### Known limits

- There is no optimistic echo. A tab switch, a badge change or a todo shows
  after the event. An overlay is added only if it feels laggy in live use.
- The badge set is deduplicated only while its entry is live (until the state
  shows the badge, 3 s, or a failure). A turn end after the entry ended but
  before the event arrives (a set whose event takes over 3 s) reads the state
  as 0 and can send one more set. It is idempotent.
- The on-view re-check fires once, at the pending entry's expiry. If a new
  request is noted meanwhile, the re-check skips again and the new request's
  own event (or refusal) is what clears the badge.
- The requested-harness memory is a guess about the daemon: if another client
  moves the active harness within 3 s, the effective id is briefly wrong, and
  a Mod+Tab pressed then steps from the requested harness, not the real one.
- `add` returns true (and the caller toasts) before the write outcome is known;
  a refused or failed room-todo write only shows as a console warning.
- The carried todo list is dropped when a room's queue drains. If the state
  never showed a sent list within 3 s and no later write follows, the next
  write starts from the state list.
- None of the four fields is in the structural key
  (`room_store/structural.rs`), so their persist is debounced (500 ms, max
  2 s) and flushed on close, as before.
- Each patch bumps the room revision, so a burst of badge changes raises it
  as well.
- At the end of batch 4 the legacy sync still existed: `rooms_apply`
  (`useRoomsSync.ts`, `roomsSync.ts`), `roomMutations`, `roomsRebase` and
  `closingHarnesses.ts`. Batch 5 removed them (see "Thin client G, batch 5").
  The webview had no local write left for these fields. The only `setRooms`
  callers in `app/src` outside tests were `useRoomsHydrate.ts` (installing the
  loaded rooms, two places) and `useRoomsSync.ts` (rebasing an event onto the
  state); the second is now `useRoomsProjection.ts`.

Figure: the view-field write path after batch 4. Renders the text above; the
text is authoritative. The `roomsSync rebase` node is the legacy path, removed
in batch 5; the projection took its place.

```mermaid
flowchart TD
    A["webview: tab switch, badge set or clear, attention clear, todo write"] --> B{"pure decision: state already there?"}
    B -- yes --> Z[no send]
    B -- no --> C["switchActiveHarness, viewFieldWrites.ts or todoWrites.ts"]
    C -. "switch and cycle read" .-> M["requestedActiveHarness: last requested, 3 s"]
    C --> Q["todos only: per-room serial queue"]
    Q --> D[rooms_execute]
    C --> D
    D --> E["RoomStore under the lock"]
    E -- "unknown_harness or unknown_room" --> R["logged, state unchanged"]
    E --> F[rooms-changed]
    F --> G["roomsSync rebase, foreign origin"]
    G --> H[rooms state]
    H -. "todos: poll 25 ms, 3 s" .-> Q
    H -. "ends the requested id or the badge set entry" .-> M
    E -. "stale_revision on a patch" .-> I[rooms_list]
    I --> J["retry, three attempts in total"]
    J --> D
```

1. The webview action asks a pure decision (`pendingPatch`,
   `attentionClearPatch`, or the active-harness check, which reads the
   requested-harness memory first) whether the state already is where it
   should be. If so, nothing is sent.
2. Otherwise the sender builds the command: `SetActiveHarness` (which notes
   the request in `requestedActiveHarness`), or a patch of
   `pendingNotifications` (which keeps a set entry, live until the state shows
   it or 3 s), `attention` or `todos`.
3. A todo write first goes through the room's serial queue, one step at a time.
4. `rooms_execute` hands the command to the `RoomStore`, which applies it under
   its lock. A refusal (`unknown_harness`, `unknown_room`) changes nothing and
   is logged.
5. The store broadcasts `rooms-changed`; `roomsSync` rebases it onto the
   client's state, the only write to `rooms` for these fields. The state
   showing the requested harness or the badge ends the send-side memory.
6. A todo step polls the state until it shows the sent list, then lets the
   next step run.
7. A patch refused as `stale_revision` reads the revision through
   `rooms_list` and goes round again, up to three attempts.

### Live checks

- Switch tabs by click, by shortcut, from the palette, from the status bar
  and by clicking a toast.
- Mod+E Files toggle, and back.
- Click a toast for a harness that was just closed: the room keeps its tab,
  no empty pane.
- A background harness ends a turn, and separately hits an API error: its
  badge appears. View it: the badge clears. Make it appear again, then focus
  the window while it is the displayed harness: it clears.
- Have an agent create a room: its attention mark clears when you open it.
- Todos: add two quickly, add then tick, add a note, remove the last one, then
  reload and see them persist. Repeat in two rooms and check they stay apart.

## Thin client G, batch 5 (#758): remove the legacy room sync

After batch 4 the webview wrote no room field locally, so the whole-record
sync had nothing left to send. Batch 5 removed it. The webview's `rooms`
state is now the daemon's snapshot (`db_load_rooms`) plus the
`skein://rooms-changed` stream, and nothing else. No wire change in batch 5:
the daemon still answered the `rooms` request `apply` (`RoomsRequest::Apply`)
and `RunnerRequest::EnsureRunning` still carried `run_shell`, but the app sent
neither, and `PROTO_VERSION` stayed 11. Both were removed later, in #970 (see
"Legacy apply request and run_shell removed (#970)").

### What was removed

| Removed | What it did |
| --- | --- |
| `roomMutations.ts` (`diffRooms`) and `roomStoreModel.testutil.ts` | Turned a change of `rooms` state into whole-record mutations; the test model |
| `roomsSync.ts`, `roomsRebase.ts`, `useRoomsSync.ts` | Sent those mutations through `rooms_apply`, rebased events onto local state, dropped own-origin events |
| `closingHarnesses.ts` | Batch 3's guard against a legacy `putHarness` bringing a closing harness back |
| The Tauri command `rooms_apply` | The app's send path for the sync |
| `registerRoomsDrainer` and `drainRoomsBounded` | Made a room command or an ensure wait for the sync to send first |
| The sync's own client id and the own-origin event filter | Skipped the echo of its own `rooms_apply` |
| `shellRespawn.ts`, `takeShellRespawn` in `useTerminalSpawn.ts`, `runShell` in `harnessEnsure.ts`, the `run_shell` parameter of the Tauri command `harness_ensure_running` | The unused client half of #932 (see batch 1's known limits). The command then still built the daemon request with `run_shell: None` (the field went in #970) |

Their tests went with them. `spawnGen` was already gone from the code
before this batch.

### What exists now

- `roomsWire.ts`: the inbound types (`RoomChange`, `RoomsChanged`), the event
  name `ROOMS_CHANGED_EVENT` and `deepEqual` (key order ignored).
- `roomChanges.ts`: `applyRoomChanges`, which applies `roomPut`,
  `roomRemoved` and `roomsOrder`. It keeps the same object for a room or
  harness that did not change.
- `roomsProjection.ts`: pure, no React and no Tauri. `begin()` starts
  buffering events and clears the watermark (calling it again is the retry
  of a failed load). `finish(rows, seq)` records the load's event seq as the
  watermark, drops buffered events stamped at or below it, applies the rest
  in arrival order and returns the rooms. After that, `apply(event)` returns
  a pure state updater, or null for an empty event or one the load already
  covers.
- `useRoomsProjection.ts`: the `rooms-changed` listener (subscribed once at
  mount, consulted outside any `setRooms` updater), the flusher and the page
  hide flush. It exposes `beginHydrate`, `finishHydrate` and `flushRoomsSave`.

`setRooms` is called only by `useRoomsHydrate.ts` (the snapshot, two places)
and `useRoomsProjection.ts` (events). Every `rooms-changed` event is applied,
whatever its origin, including the ones caused by this webview's own room
commands. `origin` is informational.

### Flush

The daemon debounces non-structural writes (500 ms, max 2 s) for every write
path. Window close, Cmd+Q, updater install and page hide therefore still call
`rooms_flush`, through `roomsFlush.ts` (`flushRoomsBounded`, bounded to 1.5 s
so an exit path never hangs). There is no client-side queue left to drain
first. A room command that has not reached the daemon when the app quits is
not waited for, except where its sender awaits it.

### Races that are gone

- Batch 2's legacy-sync revert race (a diff sending an old value back after a
  command's event) and batch 3's closing-harness race existed only because
  the client sent whole records. It sends none now.

### Known limits

- `rooms-changed` has no gap or out-of-order handling. Events are applied in
  arrival order and checked only against the load's watermark. This was
  already so.
- The event seq restarts with the daemon. A client that outlives its daemon
  must hydrate again; the watermark is reset only by `begin()`.
- `requestedActiveHarness.ts` and the in-flight tracking in
  `viewFieldWrites.ts` and `todos/todoWrites.ts` stay. They cover the time
  between sending a command and its event, which is a property of the
  projection and not of the legacy sync.
- A failed room command is still handled at each call site. A failed todo
  write, for example, only logs a console warning.
- At the time, the daemon's `rooms` `apply` request and `run_shell` on the
  ensure request were unused by the app and stayed for tests and other
  clients. #970 removed both.

Figure: the rooms state after batch 5. Renders the text above; the text is
authoritative.

```mermaid
flowchart TD
    A["webview action"] --> B["room command builders, roomPatch.ts"]
    B --> C[rooms_execute]
    C --> D["RoomStore under the lock"]
    X["daemon edits: session, boot, agent verbs"] --> D
    D --> E[rooms-changed, with seq]
    E --> F["useRoomsProjection listener"]
    F --> G{"roomsProjection.apply"}
    G -- "hydrating" --> Q["buffer"]
    G -- "seq at or below watermark" --> Z["dropped, covered by the load"]
    G -- "newer" --> H["applyRoomChanges"]
    H -- "setRooms" --> S["rooms state"]
    L["db_load_rooms: rows and seq"] --> M["useRoomsHydrate: finish(rows, seq)"]
    Q --> M
    M -- "setRooms" --> S
    D -. "non-structural writes, debounced" .-> W["rooms_flush on exit or page hide"]
```

1. The webview action builds a room command and sends it with
   `rooms_execute`. The state does not change yet.
2. The `RoomStore` applies it under its lock. Daemon-side edits (session
   capture, agent verbs; boot preparation until #785) reach the store the same way.
3. The store broadcasts `rooms-changed`, stamped with the per-daemon seq.
4. The listener in `useRoomsProjection.ts` gives the event to
   `roomsProjection.apply`. While the page is hydrating the event is
   buffered. An event at or below the load's watermark is dropped. A newer
   one becomes a state updater built on `applyRoomChanges`.
5. Hydrate asks `db_load_rooms` for rows and the seq, and
   `finish(rows, seq)` returns the rows with the buffered newer events
   applied in order.
6. The state changes only from step 4 or 5. Non-structural writes persist on
   the daemon's debounce, and `rooms_flush` asks it to write them out when
   the app exits or the page hides.

### Live checks

- Two windows or clients: each sees the other's rename, reorder, archive and
  harness add and close.
- Reload the webview mid-session: the rooms come back identical.
- Archive a room and reopen it.
- Add and close a harness of each kind, including closing one while a
  notification badge is pending on it.
- Edit todos quickly in succession.
- Change something non-structural (a todo or a badge), quit at once with
  Cmd+Q or by closing the window, relaunch and see it kept.
- Enter on an exited pane still opens the shell, and Restart harness returns
  to the tool.
- Kill skeind while the app runs, then check the rooms after it reconnects.

## Legacy apply request and run_shell removed (#970)

Batch 5 left two things on the wire that no client sent: the `rooms` request
`apply` (`RoomsRequest::Apply`, with the whole-record `RoomMutation`
vocabulary, `SkippedMutation` and `RoomsApplyOutcome`; in the daemon
`RoomStore::apply`, `apply_one` and `keep_daemon_owned`) and the `run_shell`
field of the ensure request (in the daemon `switch_to_shell`,
`harness_runner/run_shell.rs` and the `empty_shell_argv` refusal). #970
removed both. It rode the `PROTO_VERSION` 12 bump of #842, so there is one
break instead of two.

### What replaced each

- Every write to a room record is a room command through `rooms` `execute`
  (`RoomStore::execute`), plus the daemon's own field-level edits
  (`edit_harness(es)`, `edit_room(s)`). `RoomChange`, `RoomsChanged` and the
  `skein://rooms-changed` event are unchanged.
- Enter on an exited pane is the `StartShell` room command (batch 1), as it
  was in the app. The ensure request no longer writes `launch`.
- The daemon-owned field rules no longer need a "keep the stored value" step:
  `PatchRoom` and `PatchHarness` refuse those fields (`owned_field`), and a
  client value counts only in a new record (`AddHarness`, `CreateRoom`) or
  in `RepointRoom`'s parameters. A new harness starts with no claim and no
  stored size, a new room with no gate.

### Tests

Tests that set up state through `apply` or `run_shell` now use room commands
and the daemon's edits instead.

## Desired run state and two-way reconcile (#759)

As built on 2026-12-01. Before #759 the record said what existed, not what
should run. `reconcile` only stopped, a harness started when a view asked,
and a restart was a flag each webview worked out for itself. Now the record
holds the wish and the daemon acts on it in both directions.

### The two fields

Both are on `Harness` (`crates/skein-proto/src/rooms.rs`) and both are
optional, as the field policy requires.

| Field | Meaning | Absent means |
| --- | --- | --- |
| `desiredRun` (`DesiredRun`: `"running"` / `"stopped"`) | Whether the daemon should keep the harness running. `Harness::wants_run()` | Running |
| `restartGen` (`u64`) | Bumped by each `RestartHarness`. `Harness::restart_generation()` | 0 |

They are daemon-owned, in the sense of "Daemon-owned fields (#755)":
only intents write them. `OWNED_HARNESS_KEYS` (`room_store/commands.rs`)
refuses them in a `PatchHarness` (`owned_field`). `keep_daemon_owned`
(`room_store/apply.rs`) keeps the stored values when a client puts a whole
existing harness, and `clear_daemon_owned` drops them from a harness that
arrives as new, so a harness cannot be created stopped or with a
generation. Both are in the structural key (`harness_key_eq`,
`room_store/structural.rs`): a change is written at once and the observer
runs, which is what lets the runner react.

### The intents

Both are `RoomCommand`s (`crates/skein-proto/src/room_commands.rs`), run
through `rooms_execute`.

- `RestartHarness {roomId, harnessId}` clears `launch` and `shellClaim`,
  bumps `restartGen` by one and sets `desiredRun` to running. It is always a
  change, so it always bumps the room's revision.
- `SetHarnessRun {roomId, harnessId, run}` sets `desiredRun`. Refused
  `unknown_room` or `absent` like the other harness intents.

### RunSpec and the applied map

`RunSpec` (`harness_runner/desired.rs`) is what a start is derived from
besides the harness's identity: `restart_gen` and the launch mode (an absent
`launch` reads as `Tool`). `RunSpec::of` reads it from a record.

The runner keeps `applied`, a map from harness id to the `RunSpec` of the
last start attempt. An attempt counts whether it spawned, was refused or
failed. `ensure_running` compares the record's spec with the applied one
under the harness's spawn gate and writes the new one there too. A differing
spec turns the call into a restart; a missing entry is a plain start. Since
both happen under the gate, a restart is done exactly once, whatever the
number of clients and workers that ask for it at the same time. The first
asker restarts and records the spec; the others find it applied and attach.

### Reconcile rules

Triggers: the room store's observer after each applied batch, a finished
rooms load, and a client's ensure. The record's wish and the runner's state
decide:

| Record | Runner | Action |
| --- | --- | --- |
| Room archived, harness removed, or `desiredRun` stopped | Process present | Stop it, on the observer thread (`stop_unwanted`) |
| Wants running, no applied spec | No process | Start (the worker, `start_wanted`) |
| Wants running, spec differs from applied | Process present | Restart once |
| Wants running, spec equals applied | Process running | Nothing. A view's ensure attaches |
| Wants running, spec equals applied | Process exited | Nothing. It stays exited, as decided in #731 |
| Wants running, spec equals applied | Attempt refused or failed | Nothing from reconcile. A client's ensure tries again |
| Wants running, stored agent no longer listed by the CLI | No process (a first start) | Not started, recorded as an attempt. A client's ensure still can |
| Wants running, spec differs from applied, stored agent no longer listed | Process present | Restart once, like any spec change: the agent check is for a first start only |
| `desiredRun` stopped | A client's ensure | Refused, code `stopped` (`Refusal::Stopped`, `gates.rs`) |

Notes on the rules:

- An explicit stop is not undone. `harness_stop` leaves the applied spec
  in place, so the next pass sees an equal spec and starts nothing; a
  changed spec (`RestartHarness`) or a client's ensure starts it again. A
  harness the records no longer want (archived room, removed harness) and
  one whose record says `stopped` both forget their applied spec in
  `stop_unwanted`, because a stop/run flip does not change the spec: a
  reopened room, and a harness set back to running by `SetHarnessRun`,
  start again on the next pass.
- A refused or failed start is tried once per spec, not in a loop. The
  attempt is recorded before the spawn, so a harness that cannot start does
  not make the worker spin on every poke.
- Only kinds with a terminal (`HarnessKind::has_pty`) are started. `files`
  and `design` have no process.
- The stored-agent check in `start_wanted` applies to a FIRST start only,
  that is a harness with no process entry in the runner. It lists the CLI's
  agents once per (kind, folder) per pass and does not start a harness whose
  stored `--agent` name is gone (`validate_agent`). A harness that already
  has an entry goes through `ensure_running` like any spec change, so a
  `RestartHarness` on a running harness whose agent has since vanished
  restarts it instead of being marked applied unrestarted. A client's
  ensure does not make this check, so a view can still start it.
- `ensure_running` re-checks the records once more after the spawn. If the
  room was archived, the harness removed or `desiredRun` set to stopped
  while the spawn ran (`reconcile` found no entry to stop then), it stops
  what the spawn made, refuses (`room_archived`, `absent`, `stopped`) and
  removes the harness's `applied` entry, so the next wanted state starts it
  again.
- (Since #785 `RoomsLoader` replaces `BootResume` and arms the worker
  after every successful load, including one with no rooms; there is no
  preparation to be done. See "Boot preparation removed (#785)".)
  The worker starts nothing until boot preparation has armed it:
  `request_reconcile` (which `BootResume` calls once a load has left the
  preparation done) sets `starts_armed`, and a poke before that is dropped
  by the worker. So "nothing starts before a successful load and
  preparation" holds by construction and not by who happens to poke. Stops
  are unaffected, as are `reconcile_now` and a client's ensure.
- Stops are synchronous: the observer thread calls `stop_unlocked` and takes
  no gate (see "Stops"). Starts are not. A start is seconds long (session
  probe, CLI listing, sidecar, adapter attach) and the observer runs on the
  thread of whatever client wrote. So `reconcile` stops, then pokes the
  `skein-runner-reconcile` worker (`Poke`, a coalescing wake-up), which
  holds the runner weakly and runs `start_wanted` once per poke. Pokes that
  arrive during a pass make one more pass.
- `reconcile_now` does the starts on the calling thread, for tests.
  `request_reconcile` only pokes: it is what a rooms load and the daemon's
  start use, because a load must not wait for spawns.

### Daemon start

(Since #785 the text below names `BootResume`, the boot barrier and the
preparation; they are now `RoomsLoader` with no barrier and no preparation.
See "Boot preparation removed (#785)".)

D5 of docs/skeind-p2b-design.md: launching Skein continues where it left
off. Every PTY harness of every open room starts with resume, with no client
needed.

`Daemon::start_rooms` (and `rooms_starter`, the owned closure) calls
`BootResume::start_rooms`, which runs the same load and preparation as a
client's `db_load_rooms` and drops the result. `BootResume` takes a `ready`
callback, built in `daemon.rs` from a weak reference to the runner. After
every load that leaves the preparation done, it calls `request_reconcile`.
A failed preparation calls nothing and the next load retries it. The app
called `start_rooms` at the end of setup (`setup/embed.rs`), on the blocking
pool, because the load probes sessions. Since #800 skeind's `run.rs` calls
it at its own start (`spawn_blocking`), so every open room's wanted
harnesses start with no client at all. A failure there is logged and not
fatal: a client's own load and its retry card still apply.

It is safe beside a client's load. Both take the boot barrier, which
serialises them, and a harness starts at most once per spec, so a view that
mounts while the worker is starting the same harness waits on the gate and
attaches. A harness that starts with no view gets the default size, 24x80,
until the first view attaches and resizes. Output before then is dropped, as
for any detached harness (#584).

### Restart from the webview

"Restart harness" is one `restartHarness` command. `app/src/roomCommands.ts`
wraps `rooms_execute`: it drains the pending room sync, executes the
commands in one batch and throws when one is refused. The daemon bumps
`restartGen` and clears `launch` and `shellClaim`; the runner restarts the
process once; the spawn derives the argv and probes the session itself, so
`doRestart` (`useHarnessActions.ts`) writes no `cmd`. After a repoint,
`useRoomsRepoIdentity.ts` sends `restartCommandsFor` for every PTY harness of
the room once the repoint is at the daemon, and none for a gated room.

The wrapper uses its own client id, `<uuid>:commands`. The sync controller
drops events whose origin is its own client id, as the echo of its own
`rooms_apply`. The command's response carries revisions only, so the new
`restartGen` and the cleared launch must arrive through `rooms-changed`,
and that works only if the id is not the sync's. (Since batch 5 there is no
sync and no own-origin filter: the projection applies every event, see
"Thin client G, batch 5".)

`harness_ensure_running` takes no `restart` (the Tauri command passes
false). `EnsureRequest.restart` stays in the daemon for tests. (`run_shell`
counted as a restart whatever the flag said, until #970 removed it.)

### The mount key

`mountKeyFor` (`app/src/harnessMounts.ts`) is `id:restartGen:launch`, with
launch as `tool` or `shell:<argv>`. It replaces the old key made from the
argv and the local `spawnGen`. `cmd` is deliberately not in it: boot and
the spawn rewrite `cmd` without a restart, and a remount for that would
detach and re-attach a running terminal for nothing. A restart changes
`restartGen`, so every client's key moves together and each remounts and
attaches to the process the daemon restarted, with no client-local counter
to disagree.

### Figure

```mermaid
flowchart TD
    T1["Daemon start"]
    T2["Store write"]
    T3["Client ensure"]
    T4["RestartHarness intent"]
    T4 --> W["Bump restartGen, clear launch"]
    W --> T2
    T1 --> LOAD["Load and prepare rooms"]
    LOAD --> POKE["Poke reconcile worker"]
    T2 --> OBS["Observer: reconcile"]
    OBS --> UNW{"Still wanted and running?"}
    UNW -- "no" --> STOP["Stop the process"]
    UNW -- "yes" --> POKE
    POKE --> CMP
    T3 --> GATE{"desiredRun stopped?"}
    GATE -- "yes" --> REF["Refuse: stopped"]
    GATE -- "no" --> CMP{"Record spec vs applied"}
    CMP -- "none applied" --> START["Start"]
    CMP -- "differs" --> RESTART["Restart once"]
    CMP -- "equal, process running" --> ATTACH["Attach the view"]
    CMP -- "equal, process exited" --> EXITED["Leave exited"]
    CMP -- "equal, attempt failed" --> CLIENT{"Caller is a client?"}
    CLIENT -- "yes" --> START
    CLIENT -- "no" --> SKIP["Leave it"]
```

Figure 16: how a trigger becomes an action. Renders this section and
`crates/skein-daemon/src/harness_runner/desired.rs`; the text is
authoritative (non-normative). Reading it: the three triggers on the left
all end at the comparison of the record's `RunSpec` with the applied one,
and a client's ensure passes the `stopped` refusal first. The worker path
never retries an attempt at an equal spec; a client's ensure does. Start,
restart and attach all record the spec under the spawn gate.

### Not in #759

- The hydrate-time repo identity backfill and the gate flags in the daemon.
  Built in #842, see "Slice 3 remainder as built (#842)" in
  docs/skeind-p2b-design.md.
- The last known terminal size on the harness record, so a start with no
  view could use it instead of 24x80. Built in #842, same section.
- Resume marker events in the event stream. Built in #842 as the
  `skein://harness-started` event, same section.
- A UI that sets `desiredRun` to stopped. Nothing in the webview sends
  `SetHarnessRun` yet; only the daemon side exists.
- The agent listing in `start_wanted` runs synchronously on the worker with
  no timeout, so a hung CLI delays the later daemon-side starts. A client's
  ensure does not list and is unaffected.
- The #794 command group for the pty and the harness runner is now `ensure`
  (no restart flag), `stop` and `detach`. Restart and run state are
  `RoomCommand`s, not pty commands.

## Boot preparation removed (#785)

As built on 2026-12-15, part of the thin client epic (#751). Boot preparation
(`boot_resume.rs`, #731, reduced by #753) is gone. Its job was to keep stored
harness records honest after a restart. Nothing needs a separate pass for
that: the records are normalised once, while the store fills.

### What was removed

- `boot_resume.rs`: `BootResume`, the #744 barrier mutex, `prepare_with`,
  the #517 claim settle with its session probe and the origin `daemon-boot`.
- `boot_resume/plan.rs`: the #755 per-harness `BootPlan` with its stale and
  busy rules.
- `migrate_launch` (`harness_argv/launch.rs`).

No `rooms-changed` event with origin `daemon-boot` is emitted any more.
Nothing rewrites stored harness records by edits at boot.

### What exists now

- `rooms_load.rs`: `RoomsLoader` (the old `BootResume`, renamed).
  `load_rooms` runs `rooms::load_rooms`, then pokes the runner's reconcile
  worker after EVERY successful load, including one with zero rooms (#956),
  and never after a failed one. `Daemon::start_rooms` still runs it at
  skeind start. `probe_session` moved to `resume.rs`; the spawn-time probe
  uses it.
- `room_store/normalize.rs`: `normalize_loaded`, pure and idempotent.
  `RoomStore::load_with` runs it on the process's FIRST successful fill
  only, under the store lock, before the rooms are installed. It covers all
  rooms, archived ones too.

The rules, per harness that has a `cmd`:

| Record shape | What the first fill does | What spawns |
| --- | --- | --- |
| Claude, opencode or Hermes in shell mode: explicit `launch` shell, or the pre-#752 shape (a shell argv in `cmd`, no `launch`) | `return_to_tool`: `cmd` = `[program]`, `launch` and `shellClaim` cleared, `sessionId` kept | The tool, resumed if the spawn probe finds the session |
| A `shellClaim` on a Claude, opencode or Hermes record not in shell mode | Clears the claim | The tool, as stored |
| opencode in tool mode with `--port`, `--hostname` or `--continue` in `cmd` | Strips those arguments (`strip_legacy_opencode_args`, moved here) | The tool, on a port picked at spawn (#754) |
| Anything else (other kinds, and a structured Claude harness, which has no shell launch to infer) | Nothing | As stored |

The old pass only settled Claude and opencode claims. A Hermes claim on a
tool-mode record is now cleared too. That is harmless, since claims are only
written in shell mode.

Changed rooms are written at once through the store's normal persistence. A
failed write is logged and retried by the debounced write; it does not fail
the load. There is no event and no revision bump, because no client has a
baseline before the first fill. A later load in the same process never
normalises, so a shell started with `StartShell` in this skeind survives a
reload.

```mermaid
flowchart TD
    A["sqlite rows"] --> B["RoomStore::load_with"]
    B --> C{"first successful fill in this process?"}
    C -->|yes| D["normalize_loaded under the store lock"]
    C -->|no| E["install the rows as they are"]
    D --> F["install the rooms"]
    E --> G
    F --> H["write changed rooms through normal persistence"]
    H --> G["RoomsLoader pokes the reconcile worker"]
    G --> I["worker starts the wanted harnesses"]
    I --> J["spawn_argv derives the argv from the record"]
```

Figure 17: a rooms load after #785. Renders this section and
crates/skein-daemon/src/{rooms_load.rs,room_store/normalize.rs}; the text is
authoritative (non-normative).

1. A rooms load reads the stored rows.
2. On the first successful fill of the process, `normalize_loaded` fixes the
   records under the store lock. Later fills skip this.
3. The rooms are installed. Changed ones are written at once.
4. `RoomsLoader` pokes the reconcile worker, with or without rooms.
5. The worker starts each open room's wanted harnesses.
6. `spawn_argv` derives the argv from the record (see "Spawn-time argv
   (#752)").

### Why at first read

The user chose between three options on 2026-12-15: normalise at first read,
normalise at spawn, or a one-time db migration plus spawn. First read won
because it runs under the store lock before any client or harness exists.
That removes the barrier, the plan and the race handling. Normalising at
spawn would need the runner to remember which shells it started, and the
send gate, the permission hook gate and the webview would read a stale shell
mode until a spawn.

It is safe because `spawn_argv` does not read a tool kind's stored `cmd` tail
and decides shell or tool only from the explicit `launch`. A record with no
`launch` or with legacy opencode arguments already spawned correctly. (The
restart, resume and return-to-tool paths still go through
`effective_shell_argv`, which infers a shell from `cmd[0]`; see "Known
limits".) The normalisation keeps the
stored record honest for the other readers: the send gate, the permission
hook gate and the webview's mount key.

### No longer guaranteed, no longer needed

- A load that waits for another load's preparation (the barrier). There is no
  preparation to wait for.
- The origin `daemon-boot` and the `rooms-changed` event it produced.
- The stale and busy rules of the plan. The normalisation runs before any
  harness exists in this process, so no harness can be running or edited
  meanwhile.
- A session probe at load. Whether a shell claim is live no longer matters:
  the session id is kept and the spawn probes it (`harness_argv/spawn.rs`).

### Known limits

- Records still change at skeind start, in the read path. The change is
  written before any client can see a baseline, but it is a write inside a
  load.
- A failed write is only logged. The debounced write retries it, so a crash
  before that leaves the old record, and the next first fill normalises it
  again (the rules are idempotent).
- `effective_shell_argv`'s legacy inference (a shell argv in `cmd`, no
  `launch`) stays as a fallback for records the first fill did not see, such
  as one that arrives through a client put.

### Live checks

Use an isolated dev or e2e profile (docs/e2e-dev-driving.md) over a COPY of
an old `skein.db`, never the daily one.

- A harness left in its post-exit shell comes back as its tool after a
  skeind restart.
- A harness with a shell claim resumes the claimed session.
- An opencode harness with an old stored `cmd` starts and reports a port.
- Enter on an exited pane, then reload the webview: the shell stays.
- A profile with zero rooms still starts a harness added afterwards.
- The log shows no "boot resume" lines.

## Slice 4 as built (#732)

The daemon's `PhaseService` is the authority for harness phase. The
webview runs no phase machine. `app/src/harnessActivity.ts` is a mirror
of the daemon's stream (`app/src/phaseMirror.ts`) with the read surface
the old store had: `get`, `phaseSnapshot`, `subscribe`,
`subscribeTransitions`, `subscribeDelegationDeferred`, the hooks and the
labels. `app/src/subagents.ts` and `backgroundTasks.ts` serve the
daemon's live lists. Badges, toasts, OS notifications and status labels
stay in the frontend, driven by the mirrored transitions.

The code is `crates/skein-daemon/src/harness_phase/`. Tests sit in
`tests/` subfolders beside the files they cover.

| File | The question it answers |
| --- | --- |
| `machine.rs` | What is the phase of each harness, and what does a tick change? (`PhaseMachine`) |
| `lifecycle.rs` | What do spawn, exit, attach, detach and a session switch do? |
| `io.rs` | What do PTY output, a keystroke and a submitted prompt do? |
| `permission.rs` | When does a permission dialog open, and what clears it? |
| `deferral.rs`, `work.rs` | Is an end of turn deferred while subagents or background tasks still run, and until when? |
| `screen.rs` | What does the rendered Hermes screen say (`waiting`, `running`, `unknown`)? |
| `supervisor.rs`, `supervisor_state.rs`, `invariants.rs` | Is the machine's state consistent with the facts, and what repairs a stale one? |
| `subagents.rs`, `background_tasks.rs` | Which delegated work is outstanding per harness? |
| `patterns.rs` | Does the screen tail end in a waiting prompt? |
| `constants.rs`, `types.rs` | The thresholds and the vocabulary (phase, source, transition) |
| `translate/` | What does one Claude, opencode or Hermes event mean for the machine? |
| `service.rs` | Who owns the clock and the lock? (`PhaseService`; the tick thread became the deadline driver in #761: `driver.rs`, `deadline.rs`, see "Slice 5 as built, part B") |
| `stream.rs` | What does the service publish, and who writes the log rows? (`PhaseUpdate`, the `skein-phase-out` thread) |
| `transcript_sampler.rs` | How often is a Claude transcript statted for the supervisor? (`TranscriptSampler`) |
| `sinks.rs` | How do adapter events reach the service beside a client's own sink? (phase sinks, `Tee`) |
| `client_input.rs` | What does the webview still have to tell the daemon? (`ClientPhaseInput`) |

Pieces outside it: `pty/observer.rs` (`PtyObserver`),
`harness_runner/phase_tap.rs` (the runner's observer),
`harness_runner/events.rs` (the phase sinks the app tees, and
`release_events`), `agent_api/phase_tap.rs` (the hook routes),
`harness_work_hermes/attacher.rs` (the Hermes work poller) and
`daemon.rs` (the facts closure for the supervisor). In the app,
`commands/harness_phase.rs` has the two commands, `harness_phase_input`
and `harness_phase_snapshot`.

### The port

The machine is pure. Time is injected as `now_ms`, and it has no
globals, threads or I/O. The TypeScript listeners became outboxes:
`drain_transitions`, `drain_changed` and `drain_delegation_armed`.

The vitest tables were ported as the spec before the machine was
written to pass them. There are about 350 `#[test]` functions under
`harness_phase/`. The cases that test code staying in the webview are
marked `// NOT PORTED` with the reason: status labels and room
aggregation (display), the `canSendPrompt` gate (send), and the mocked
`invoke` and `Channel` plumbing assertions.

The workspace has no regex dependency. The eight waiting-prompt regexes
of the old `harnessPatterns.ts` are a hand-written matcher
(`patterns.rs`) that reproduces the JavaScript semantics they use: ASCII
case folding, `$` at line terminators, JavaScript `\s` and ASCII `\b`.

`PhaseService` is the driver. It holds the machine and the translators
behind one `std::sync::Mutex`. The clock is read and the facts are
gathered before the lock is taken. A poisoned lock is taken over. One std
thread, `skein-phase-tick`, calls `tick_once` every 1 s: the machine's
tick, then the supervisor. It holds only a `Weak` and ends when the
service is dropped, and a panic in one pass is logged and the next one
runs. (#761 replaced this thread with the deadline driver and a separate
supervisor thread: see "Slice 5 as built, part B (#733), and the deadline
driver (#761)". The "every second" below is history.)

### The output side

After every call and every tick the service builds a `PhaseUpdate` for
each changed harness (`stream.rs`):

| Field | Meaning |
| --- | --- |
| `seq` | One process-wide counter |
| `harnessId`, `roomId` | Which harness |
| `view` | A `PhaseView`, the part of the record that goes to clients; `null` means forgotten. The machine's own `HarnessActivity` is never serialized |
| `subagents`, `backgroundTasks` | The live lists |
| `transitions` | The phase changes in this update, oldest first |
| `delegationArmed` | The #277 deferral armed in this update (#381) |

The update goes onto an unbounded channel under the lock. One thread,
`skein-phase-out`, drains it in order. For each update it writes one
`harness_events` row per transition, then emits `skein://harness-phase`.
No database write or emit happens under the phase lock, and rows and
events keep lock order. Each message is handled under a panic guard: a
panic in the event sink or the database layer is logged (target
`skein::phase`) and the thread keeps going. A failed channel send is
logged once.

`PhaseView` had two groups of fields in this slice. Display and
notifications: `phase`, `phaseSince`, `spawnedAt`, `hasUserInput`,
`permissionTool`, `permissionAgentType`, `delegatedCount`,
`lastTurnSignal`, `lastSubmitAt`. The send gate: `authoritative`,
`adapterHeard`, `adapterSilent`, `launchSignalAt`, `lastOutputAt`,
`questionOpen`, `delegationDeferredAt`, `injected`. The second group
existed only because `canSendPrompt` still decided in the webview; #733
part B removed it, and the view is the display set alone (see "Slice 5 as
built, part B"). A test pins the exact key set, so adding a field is a
deliberate act. Today `PhaseView` lives in the daemon crate (`stream.rs`);
moving the phase wire types to `skein-proto` belongs with the transport
work.

The throttle compares views, so a change to a field that is not on the
wire makes no update. In this slice an update that differed from the last
one only in `lastOutputAt` waited for the tick; with that field gone, PTY
output alone makes no update. Anything with a transition or an armed
deferral goes out at once.

`harness_phase_snapshot` gives a freshly loaded webview the current
state, one update per known harness at the current `seq`. The mirror
listens first and buffers. It applies the snapshot, then the buffered
updates with a higher `seq`, then applies live updates directly. A failed
snapshot, and the listen, are retried for as long as the app runs (1 s
apart for the first five attempts, then every 5 s) while live updates
apply. The mirror drops any update whose `seq` is not above the last one
applied for that harness. `onFirstSnapshot` fires once, when the first
snapshot is applied. Mail display (`useMailDisplay.ts`; delivery itself moved to the
daemon in #733) and the Claude
version watch (`useClaudeVersionWatch.ts`) re-run their checks on it,
because a reload produces no transition for a harness that is already
`waiting`.

In this slice the mirror stamped `lastOutputAt` locally from its own PTY
output (`stampOutput`), so the webview's send gate did not read the
throttled value. Part B deleted both the gate and the stamp. The
screen-reading feed (`screenPhaseTick.ts`) re-sends an unchanged reading
after a respawn.

The app writes no `harness_events` rows. `db_record_harness_event` and
`useTransitionLog.ts` are gone. The `user-restart` and
`version-auto-restart` rows are written by the daemon when it hears the
client input `restartRequested`. That row is not a machine transition: it
changes no state and is not on the stream.

### The inputs

| Group | Input | How it reaches the machine |
| --- | --- | --- |
| Daemon | Spawn, restart, stop | `HarnessRunner` calls `spawned` through the observer, and `forget` on a stop or a failed restart. A restart's `spawned` clears the old record itself. A retired observer drops the old process's late output and exit |
| Daemon | Every PTY output chunk and the exit | `PtyObserver` on the `SinkSlot`, whether or not a view is attached |
| Daemon | Claude and opencode adapter events | The adapters the runner attaches deliver into the phase sinks |
| Daemon | Hermes work events | `HermesWorkAttacher` attaches the poller itself: at spawn when the record has a session id, otherwise from the `on_session_start` hook. A late hook attaches no poller when the harness's record is absent or `exited` |
| Daemon | Claude `PermissionRequest` hook | `/api/harness/permission` calls `phase_permission`. It is dropped in post-exit-shell mode unless the stored shell claim accepts it. Both are read from the record. The webview has no listener for it |
| Daemon | Hermes status hooks | `phase_hermes_hook` into the Hermes translator |
| Client, teed | Claude and opencode event channels | The app attaches its own channel with `Tee::new(client sink, phase sink)`. The new attach replaces the daemon's adapter, so the phase sink goes with it |

The variants of `ClientPhaseInput` go through `harness_phase_input`
(`{harnessId, input}`), one tagged enum. Each is something only the
client can know. (Ten variants in this slice; part B removed
`promptSubmitted` and `recoverUnheardSilence`, leaving eight.) The call is
fire-and-forget: `phaseInput.ts` swallows
any failure. The command is `async` so a keystroke does not run on the
main thread.

| Variant | Sent when | Why only a client knows |
| --- | --- | --- |
| `input` | A keystroke in the xterm, with the empty-composer flag | The daemon sees PTY bytes, not xterm's `onKey`, and not whether the composer was empty |
| `promptSubmitted` (removed in part B) | A prompt goes through the #238 seam | The seam is a webview paste |
| `muteInducedOutput` | The client is about to cause a redraw (focus) | Only the client knows it caused the output |
| `screenReading` | The rendered Hermes screen reads `waiting`, `running`, `unknown`, or null to clear (#623) | Only the xterm buffer has the rendered screen |
| `hermesLaunchPoll` | One 500 ms Hermes launch poll, with whether the screen read `waiting` (#625) | Same: it reads the screen |
| `launchSignal` | The Claude CLI reported its own launch (`SessionStart`) | The hook decision depends on shell-claim and session-follow state that stays client-side |
| `sessionSwitched` | The tail was re-pointed: `clear`, `resume`, `fork` or `startup` (#116, #539) | Same |
| `recoverUnheardSilence` (removed in part B) | A mail nudge's lost first paste (#404) | The paste was the webview's |
| `startFailed` | A start produced no process (a refused agent, a failed ensure call). Wire: `{"kind":"startFailed"}` | The client holds the agent verdict check. The record becomes `exited` |
| `restartRequested` | The user or the version auto-restart asks for a respawn. Wire: `{"kind":"restartRequested","source":"user-restart"\|"version-auto-restart"}` | The client decides to restart. The daemon writes the row |

Inputs enter through `HarnessRunner::client_phase_input`
(`harness_runner/client_input.rs`), which `harness_phase_input` calls.
`startFailed` and `restartRequested` carry no room id. The entry point
drops both unless the harness is in a stored room, and uses the stored
room id for the record or row. It also drops `startFailed` while the
harness has a live PTY or a spawn in progress. These two can create a
record or a row, so the daemon does not trust a client's ids. All other
inputs pass straight to `PhaseService`.

### Deviation from D2

D2 says the daemon sees stdin writes itself and the client only adds the
empty-composer fact. As built, the client reports each keystroke as an
input (the data and the flag), and the daemon does not tap stdin. The
machine counts only keystrokes (xterm `onKey`), while the PTY's stdin
also carries pastes, mail nudges, focus reports and terminal replies.
Tapping all writes would change the decisive-input rule.

Likewise the Claude `SessionStart` hook's launch signal and session
switch are forwarded by the client (`app/src/useHarnessHookEvents.ts`),
and the hook route does not feed them. The shell claim, the session
follow and the startup adoption stay client-side.

### The double attach

The double attach stays for Claude and opencode, on purpose. The webview
still attaches its own event channel (`claude_events_attach`,
`opencode_events_attach`), teed into the daemon's phase sink, because
consumers that are not phase remain in the webview. When the client
detaches, `release_events` hands the adapter back to the runner.

| Consumer | Channel it keeps | File |
| --- | --- | --- |
| Claude `cli_version` (version notice, auto-restart) | Claude event channel | `claudeVersionStore.ts`, `harnessEventsClaude.ts` |
| opencode session capture and follow, observed agent label | opencode event channel | `harnessEventsOpencode.ts`, `opencodeShellFollow.ts` |
| Hermes session capture, `hermes_actions_turn_end` | Hermes hook event (`HERMES_HOOK_EVENT`) | `harnessEventsHermes.ts` |

Hermes work is different. The daemon attaches the work poller itself
(`harness_work_hermes/attacher.rs`) and the webview no longer consumes
it.

### Mail delivery

Mail delivery (#329, #381) was client-triggered through slice 4 and moved
into the daemon in #733 part A: see "Slice 5 as built, part A". The
webview no longer triggers it, gates it or writes its bytes.

### Agent verbs

The `harness_phases` round trip is deleted. The agent verbs read
`PhaseService` (`agent_api/verbs/room_listing.rs`, `harness_snapshots`).
A harness the service has no record of reads `unknown`, with null counts.
`list_rooms`, `get_room` and `list_harnesses` no longer depend on a
webview.

### The supervisor

The supervisor runs in the daemon on the tick (since #761, on its own
thread every 5 s: see "Slice 5 as built, part B"). Its effects log under
`skein::supervisor` at the invariant's own severity: a violation at info,
warn or error as the invariant defines, `cleared` at info, a recovery at
info, and its outcome at info when applied and warn when not. The line
shape is the TypeScript supervisor's (`supervisor harness=<id> code=<code>
violation evidence=...`). The facts for the tick come from
`daemon.rs` (`start_phase_ticker` then, `start_phase_driver` now):

- Whether an adapter is attached, per harness, from the three adapter
  registries.
- Claude transcript samples from `transcript_sampler.rs`: one stat per
  Claude harness every 15 s, the newest 8 kept. They reset when the
  session id changes, the harness is respawned, or the attach stops being
  Claude. They feed `tail_silent_file_growing`.

`mail_held` got no facts in this slice. #733 part B added them: see "Mail
facts for the supervisor" in "Slice 5 as built, part B".

### A behaviour change

The daemon attaches its adapter at spawn. A fresh Claude harness
therefore reads `spawning` until its launch signal, and then `waiting`.
The old webview machine in a dev build often saw PTY output first and
read `running`. When a folder-trust dialog delays the `SessionStart`
hook, a 15 s launch-silent fallback (`LAUNCH_SILENT_AFTER_MS`) moves the
harness on.

```mermaid
flowchart LR
    H[Harness process]
    T["Daemon taps"]
    S["PhaseService"]
    O["Output thread"]
    D["harness_events"]
    M["Webview mirror"]
    F["Frontend consumers"]
    I[harness_phase_input]
    A["Agent verbs"]
    H -->|"1 output, exit, transcript, hooks"| T
    T -->|"2 events and hooks"| S
    S -->|"3 updates"| O
    O -->|"4 one row per transition"| D
    O -->|"5 skein://harness-phase"| M
    M -->|"6 mirrored state, transitions"| F
    F -->|"7 keys, screen, signals"| I
    I -->|"8 client inputs"| S
    A -->|"9 phase and work reads"| S
```

Figure 11: the daemon decides the phase, publishes it, and the webview
mirrors it. Renders section "Slice 4 as built" and
crates/skein-daemon/src/harness_phase/; the text is authoritative
(non-normative).

1. The harness process writes output and eventually exits. The PTY
   observer hears both, whether or not a view is attached. The adapters
   tail the tool's own transcript or event stream, and the hook routes
   hear the CLIs' hooks.
2. The taps feed `PhaseService`: PTY output and exit, adapter events
   through the phase sinks (the webview's teed Claude and opencode
   channels reach the same sinks), the Claude permission hook (gated on
   shell mode and the stored shell claim) and the Hermes hooks and work
   poller. A tick every second runs the machine and the supervisor (since
   #761 a deadline driver ticks the machine when something is due, and a
   separate thread runs the supervisor every 5 s: Figure 14).
3. After each call and each tick the service hands one `PhaseUpdate` per
   changed harness to the output thread, under the lock and in order.
4. The thread writes one `harness_events` row per transition. The
   daemon also writes the restart row here.
5. Then it emits `skein://harness-phase`. A freshly loaded webview first
   reads `harness_phase_snapshot` and drops updates at or below its `seq`.
6. The mirror holds the latest view, subagents and tasks per harness
   and notifies the frontend consumers: badges, toasts, OS notifications,
   status labels and mail delivery.
7. The frontend observes what the daemon cannot: keystrokes, the rendered
   Hermes screen, a submitted prompt, the focus mute, the Claude launch
   and session decisions, a failed start and a restart request.
8. It forwards those through `harness_phase_input` and the runner's
   `client_phase_input`, which validates the two that name a record or a
   row, then the service applies them.
9. The agent verbs read phase and outstanding-work counts from the
   service directly.

### Known limits

- With no client attached, the Hermes screen phase reads `unknown`
  (#584). The machine treats "no client reporting" as an `unknown`
  reading.
- `mail_held` got no facts at the end of this slice; resolved by #733
  part B.
- (Closed by #758.) The shell claim used to reach the daemon through
  debounced room saves, so a permission ping within that window could be
  gated against the old claim. `shellClaim` is now in the structural key
  and written through `SetShellClaim`, at once.
- The mirror lags the daemon by one update. A read straight after a
  forwarded input sees the old record.
- An update that changes only `lastOutputAt` reached the mirror within
  about 1 s. Gone with the field (#733 part B): output alone makes no
  update.
- The screen reading is forwarded only while the webview samples it, and
  only when it changes (`screenPhaseTick.ts`).
- `startFailed` and the restart row depend on a client. With none, a
  refused start leaves no `exited` record and a restart writes no row.
- During the attach swap, two sources can briefly feed one translator:
  the daemon's adapter until the client's attach replaces it, and the
  client's channel after.
- After a relaunch that resumes a Claude conversation,
  `tail_silent_file_growing` can fire once and clear about 20 s later
  without anything being wrong. On resume Claude appends a small row that
  produces no adapter event (2026-11-13: two resumed Claude harnesses,
  each `grewBytes=267 silentFor=61999ms`, cleared after 17 s and 21 s).
  The invariant only logs. The flipped build confirmed the row is
  `bridge-session`.
- After `/exit` and Enter for shell, the harness still reads `waiting`: the
  Claude adapter is attached by kind, not by the spawned program. This
  pre-dates #732.
- `permission_orphaned` can warn on a dialog that is still open (a
  transcript row for the awaiting tool counts as later work). It only
  logs.
- A resumed harness reads `waiting` from the replayed end of turn before
  its TUI is ready. The launch-settle rule guards the send gate (it was
  `launchReady.ts`; the daemon's gate holds it since #733 part B).

### Live verification

Shadow runs, 2026-11-12. Before the flip, an isolated dev instance on
Windows was driven over CDP twice with the Rust machine running beside
the TypeScript one and a comparator logging the differences.

- Run 1: a Claude turn, a permission dialog, a short subagent,
  `/context`, an opencode busy/idle cycle, a shell, a reload, `/exit` and
  an app restart. 42 transitions paired, 14 did not. Three were the
  webview's rebuild rows after the reload. Eleven were attach order: the
  daemon attaches at spawn and goes `spawning` to `waiting`, where the
  TypeScript machine saw output first and went to `running`. One launch
  took the 15 s launch-silent fallback behind a folder-trust dialog.
- Run 2 (after fixes): a fresh Claude launch, a turn, a background
  subagent and a background task that outlived the turn, a reload, Restart
  harness, a shell and an opencode cycle. 21 paired, 4 did not: two
  attach order, one a reload losing the TypeScript side's deferral, one a
  comparator miss on a real restart.
- Run 3 (the part 1 build, by another room on 2026-11-13; three launches:
  fresh, normal relaunch, kill and relaunch): 9 unpaired transitions, all
  of the attach-order class above. The webview's machine went `spawning`
  to `running` on PTY output and then read `running` for an idle Claude,
  where the Rust machine went `spawning` to `waiting` on the launch
  signal, or after the 15 s launch-silent fallback behind a trust prompt.
  Two `tail_silent_file_growing` lines also appeared (see Known limits).

The end states agreed in every case. Not covered live: a subagent's own
permission dialog, a background task reaching its ceiling, a real
opencode reply, Hermes, opencode v2, remote harnesses, macOS and Linux.
The comparator and its target (`skein::phase_shadow`) are deleted.

#### After the flip

On 2026-11-13 an isolated dev instance on Windows (own profile, Claude Code
2.1.323) was driven over CDP on the flipped build, across three launches:
fresh, normal close and relaunch, and kill by PID and relaunch. One room on
a scratch worktree held a Claude harness, a shell harness and a second
Claude harness. 54 `harness_events` rows were written, all by the daemon.
No row was duplicated (same harness, from, to and source within 1 s). The
log held no ERROR line and no panic.

| Case | Result |
| --- | --- |
| Fresh Claude launch | One row `spawning -> waiting` (`l2c1-claude-session-start`). The UI read waiting and never `running`. |
| A short turn | `waiting -> running` (`l2c1-claude-user-prompt`) and `running -> waiting` (`l2c1-claude-end-turn`), once each. |
| `/context` | No row. The UI stayed waiting. |
| Main-session permission dialog (manual mode) | `running -> permission` (`l2c1-claude-permission-request`), UI "permission needed · Bash". A keystroke cleared it (`permission -> running`, `user-input-permission`), then the end of turn. |
| Webview reload with a dialog open | The UI showed permission again from the snapshot. The reload wrote no row, the terminal repainted, and the answer cleared it. |
| A subagent's own dialog | UI "permission needed · general-purpose · Bash". Cleared by the keystroke, not by the subagent's tool result, which this run did not exercise. |
| A background shell command outliving the turn | UI "background · 1 task" for about 70 s, no `waiting` meanwhile. Then `running -> waiting` on the session's own next end of turn. No `delegation-settled` row was needed. |
| Shell harness | `spawning -> running` (`pty-output`), `running -> idle` (`l2a-idle`), back to `running` on new output. |
| Agent API `list_harnesses` from the shell harness | Phase and outstanding counts matched the UI in four samples, one of them with a live background task. |
| Mail (`send_message` from the shell harness to the waiting Claude harness) | Delivered and a turn started in all three tries: plain, sent just before a reload, sent two seconds after a reload. |
| Restart harness | Exactly one `<previous> -> spawning` row with source `user-restart`, then the launch rows. |
| `/exit` | `waiting -> exited` (`pty-exit`). |
| Normal close and relaunch, and kill and relaunch | Every harness got its phases from the daemon. The resumed Claude harnesses read waiting. Nothing failed to start. |

Seen in this run:

- On a resume (Restart harness, app relaunch) the first row is
  `spawning -> waiting` with source `l2c1-claude-end-turn`, 20 to 65 ms
  after the spawn. It is the replay of the transcript's last end of turn at
  attach, before the TUI has painted. The send gate's launch-settle rule
  (`app/src/launchReady.ts`) keeps a paste from going in that early.
- After `/exit` and Enter for shell, the pane is a plain shell but the
  harness reads `waiting` (the same replayed row), and stays so through
  Restart harness and a relaunch. The Claude adapter is attached by harness
  kind, not by the spawned program
  (`crates/skein-daemon/src/harness_runner/adapters.rs`, `attach_claude`).
  The webview's attach made the same decision before the flip
  (`hasClaudeTranscriptTail`: kind and a session id), so this is not new
  with #732. Not fixed here.
- `permission_orphaned` (arm `turn_moved_on`) was logged at WARN about 11 s
  into two dialogs that were still open, and cleared when they were
  answered. The rule is unchanged from the TypeScript supervisor: a
  transcript row for the tool awaiting the dialog counts as a later work
  signal. It has no recovery, so it only logs.
- `tail_silent_file_growing` was logged once after each relaunch for the
  resumed Claude harness (`grewBytes=267` and `268`, about 60 s after the
  resume). Claude appends a `bridge-session` row at resume, which produces
  no adapter event.
- A webview reload made the shell harness go `idle -> running` once
  (`pty-output`): the re-attach repaint's resize made the shell redraw.
  Fixed after the run: the repaint now sends the induced-output mute before
  each resize (`app/src/terminalRepaint.ts`).

Not covered live: opencode, Hermes, remote harnesses, macOS and Linux; the
delegation and background-task ceilings; a subagent dialog cleared by the
subagent's own tool result; an unknown agent name (`startFailed`).

After this run the stream's payload was narrowed from the machine's record
to `PhaseView` and the repaint mute was added. A shorter second run on that
build is recorded below.

Second run, same day and setup, fresh profile, two launches: a fresh
Claude launch, a turn, a main-session permission dialog with a reload
while it was open, a shell harness reloaded twice while idle, the agent
API, mail, Restart harness, a background task outliving the turn, and a
normal close and relaunch. 22 rows, none duplicated, no ERROR line. All
nine cases behaved as in the first run. The two reloads wrote no row for
the idle shell. The `user-restart` row carried the room's own id. The
status text, the permission tool name and the "background · 1 task"
label arrived through `PhaseView`. `permission_orphaned` was logged once
more, on the dialog that stayed open across the reload.

Observed, not a result of this slice: after an app kill and relaunch a
Claude harness was spawned with `--session-id` for a transcript that
already existed and exited with "Session ID ... is already in use", with
no earlier claude process alive; after `/exit` and Enter for shell, the
harness came back as a shell on relaunch and Restart harness also
started the shell (both fixed by #752: see "Spawn-time argv"); New Room on a linked worktree's path resolved to the
main checkout with a trailing slash and tailed the wrong transcript
directory.

## Slice 5 as built, part A (#733)

Part A moved prompt and mail delivery out of the webview. The daemon's
`prompt_delivery/` is now the one deliverer: the `skein-delivery` worker
thread owns `DeliveryCore`, and every prompt write goes through it and
`PtyManager::write`: the automatic mail nudge, the review nudge, a
prompt-library item and deliver-now. The webview writes no prompt bytes.
It keeps human keystrokes and `insertText` (a file drop).

### The gate

`gate.rs` ports `canSendPrompt` and adds the one check the webview never
needed. A send is refused unless all of these hold:

- the kind has the `pty` capability, and there is a live PTY and a phase
  record;
- the stored record `runs_its_tool` (#763): a post-exit shell gets nothing;
- no permission dialog and no open question;
- a safe stopping point: `waiting`, or `running` with a #277 deferral
  armed (#381);
- an authoritative, heard adapter that is not silent;
- #215 injection, and the launch has settled (#404);
- bracketed paste, for a multi-line body and for kinds that require it.
  The daemon tracks it from DECSET 2004 in the PTY output.

### Triggers and timers

The worker re-checks on: mail stored (the `notify_mail_changed` hook,
`AgentApiState::set_mail_hook`), phase transitions, a deferral armed, a
spawn and a forget (the `PhaseService` listener,
`harness_phase/listener.rs`), and a client facts report that is a
Held-to-Clean draft or the first one since a spawn (every report is stored,
but a keystroke alone triggers no check). The core's own
timers: a 150 ms gap from paste to Enter, Claude Enter retries at 2 s,
4.5 s and 8 s (#380), a 13 s settle and then a rollback (#388), and a 2 s
retry for up to 60 s. Held mail goes out on the next `waiting`.
`daemon.rs` (`start_delivery`) binds the three hooks: the listener, the
runner's PTY output tap (`HarnessRunner::set_output_tap`, which feeds the
paste-mode tracker and the quiet clock) and the mail hook.

### What the client still reports

Two facts only a client can see go to `harness_client_facts`: the
composer-draft state and the user-input counter, each report carrying a
rising per-harness number (seeded from the clock, so a reloaded page
outranks the old one) so the daemon drops one that arrives out of order.
While mail is held the client also re-reads the screen every 2 s
(`heldRecheck.ts`), because that is what releases an unknown-draft latch.
A client that never reports reads as clean and 0, so delivery works with no
client attached.
Two events go back: `skein://mail-held` (a harness's mail starts or stops
being held by the draft guard) and `skein://delivery-seam` (a paste or an
Enter the daemon wrote, which the client's draft tracker must hear and
must not count as typing). The commands are `harness_send_prompt`,
`mail_deliver_now`, `harness_client_facts` and `mail_held_snapshot`
(`app/src-tauri/src/commands/delivery.rs`). The daemon records its own
submit and the #404 recovery itself, by calling `PhaseService::prompt_submitted`
and `recover_unheard_silence` from `prompt_delivery/daemon_env.rs`. Part A
left both as client input variants; part B removed them (see "Slice 5 as
built, part B"). Part B also added a read-only command, `harness_gate_check`.

```mermaid
flowchart LR
    MAIL["Mail stored"]
    LIS["Phase listener"]
    CF["Client facts"]
    W["Delivery worker"]
    G["Gate"]
    P["PTY write"]
    H["Harness"]
    UI["Webview"]
    CMD["Tauri commands"]
    MAIL -->|"1 notify_mail_changed"| W
    LIS -->|"2 transitions, deferral, spawn, forget"| W
    CF -->|"3 draft, input counter"| W
    CMD -->|"4 send_prompt, deliver_now"| W
    W -->|"5 can this go"| G
    G -->|"6 allowed"| P
    P -->|"7 paste, Enter"| H
    W -->|"8 mail-held, delivery-seam"| UI
    UI -->|"9 harness_client_facts"| CF
    UI -->|"10 manual sends"| CMD
    UI -->|"11 gate check: tooltips, file drop"| CMD
    CMD -->|"12 read-only check"| G
```

Figure 12: how a prompt reaches a harness after #733 part A, plus the
read-only gate check of part B. Renders sections "Slice 5 as built, part A"
and "Slice 5 as built, part B" and
crates/skein-daemon/src/prompt_delivery/; the text is authoritative
(non-normative).

1. Storing a mailbox message calls the mail hook, which sends
   `MailChanged` to the worker.
2. The phase listener, which runs under the phase service's lock and only
   sends on a channel, forwards transitions, an armed deferral, a spawn and
   a forget.
3. The client's facts (a draft, the input counter) change the worker's
   shared state and wake it.
4. A manual send and deliver-now arrive through the Tauri commands, which
   block on the worker with a timeout and hold no daemon lock.
5. Every send, automatic or manual, asks the gate first.
6. If the gate allows it, the worker writes through `PtyPort` (the real
   runner and `PtyManager`). A refusal is held (mail) or returned (manual),
   and retried by the timers.
7. The bracketed paste goes in, then Enter after the gap, with the retries
   and the settle rollback described above.
8. The worker emits `skein://mail-held` and `skein://delivery-seam` to the
   webview.
9. The webview reports the composer draft and the user-input counter.
10. Buttons (Nudge, the actions menu, deliver-now) call the commands.
11. Part B: a disabled-button tooltip and the file drop ask whether a send
    or an insert would be allowed now. They call `harness_gate_check`.
12. That command asks the same gate, through the worker, and changes
    nothing.

### Not done, left for part B

Done: see "Slice 5 as built, part B (#733), and the deadline driver (#761)".

### Known limits

- Hermes reaches `waiting` only from a client's screen reading, so with no
  client it gets no mail (#584).
- A keystroke can reach the PTY slightly before its client-facts report,
  so a draft that began a moment ago may not yet hold mail back.

## Slice 6 as built (#734)

The daemon now executes `create_room`, `close_room`, `open_harness` and
`close_harness` itself (D4), over slice 1's `RoomStore` and slice 3's
`HarnessRunner`, and a room's agent token follows the room's lifecycle
(D1). Nothing here asks a webview to create, archive or remove a record.
The code is in `crates/skein-daemon/src/agent_api/`:

- `verbs/room_create.rs` with `room_create/worktree.rs` (inspect the
  folder, name the branch, cut the worktree: a port of `createRoomArgs`)
  and `room_create/record.rs` (the `Room` record, a port of `buildRoom`,
  and the `skein://agent-room-created` event).
- `verbs/harness_control.rs` (`open_harness`, `close_harness`),
  `verbs/harness_build.rs` (resolve `(kind, agent)`, build the harness
  record, `spawn_without_client`), `verbs/room_close.rs` (`close_room`),
  `verbs/close_apply.rs` (the `files.dirty` question and the store
  mutation) and `verbs/room_naming.rs` (room names, the branch template).
- `token_lifecycle.rs` (the revoking observer) and `daemon_handles.rs`
  (how the agent API reaches the store, the runner and the harness
  config; `Daemon::build` sets them once after both exist).

The verbs write to the store under origin `daemon-agent`. The old
webview handlers and the `agentRequests*.ts` helpers are gone. The four
verbs serialise their final step: `DaemonHandles.verb_lock` (a tokio
`Mutex`, taken by `lock_verbs` in `verbs/close_apply.rs`) is held across
re-reading the room from the store, re-checking it (`not_found`,
archived, `last_harness`, `room_full`, name numbering) and applying the
mutation, so two verbs cannot both pass a check against the same state.

```mermaid
flowchart LR
    A["Agent verb"]
    V["Verb guards"]
    S["RoomStore"]
    R["HarnessRunner"]
    C["Client"]
    A -->|"1 call"| V
    V -->|"2 apply, origin daemon-agent"| S
    S -->|"3 rooms-changed, agent-room-created"| C
    V -->|"4a no client: ensure_running"| R
    C -->|"4b client: view mounts, spawns"| R
    V -.->|"5 files.dirty, design.*"| C
```

Figure 13: a slice 6 verb. Renders this section and
crates/skein-daemon/src/agent_api/verbs/; the text is authoritative
(non-normative).

1. The call passes the same guards as before: the tool group switch, the
   rate cap, scope, the sign-off for `close_room`.
2. The daemon resolves `(kind, agent)`, checks that a `prompt` could be
   delivered, then applies the mutations to the store. Nothing exists
   before the checks pass.
3. The store broadcasts `rooms-changed`. `create_room` also emits the
   one-way `skein://agent-room-created`, with the payload `{roomId,
   roomName, harnessName, harnessId, kind, requesterRoomName}`, which the
   webview turns into the "room created" toast (`useAgentRoomCreated.ts`).
4. The spawn rule. "Attached" is `AgentApiState::has_client()`: a
   `ClientRequests` was supplied and its `is_attached()` is true (the
   default; the Tauri app answers true while it has at least one webview
   window). With no client attached the daemon calls
   `ensure_running` itself, at 24x80 (the runner's default for a request
   with no size). With a client attached it does not: the client's view
   mounts the new harness and spawns it at the real terminal size. Only
   PTY kinds spawn; `files` and `design` have no process. A failed spawn
   does not undo the record; the harness reads as exited, as a failed
   spawn from a view does.
5. The only questions that still reach a client are the design verbs
   and `files.dirty`.

### What the verbs resolve

`kind` defaults to `claude`; `remote` is refused (it needs a host only
the user can type). `agent` defaults to the daemon's per-kind default
(`settings.json` `defaultAgents`, slice 2) and is checked against the
CLI's own listing as before. A new room's branch is the built-in
`skein/{slug}` unless the caller gives `branch`. The room opens in the
background and the active room and harness are never changed.

### The unsaved-buffer question

Unsaved Files text lives only in a client (`filesRegistry`). When
`close_harness` closes a `files` harness, or `close_room` archives a room
that has one, and a client is attached, the daemon sends one request kind,
`files.dirty`, with `{harnessIds}` and a 5 s timeout. The answer is
`{dirty: [{harnessId, names}]}`, only harnesses with a dirty buffer
(`agentRequestsFiles.ts`). Any name refuses with `unsaved_files`. Nothing
is asked when no `files` harness is involved, and with no client
attached there is nothing unsaved, so the close proceeds. A client that
is attached but does not answer refuses the close: an unanswered question
is never a yes. `permission_open` is no longer a client's call: the
daemon reads the harness's phase from its own machine (slice 4).

### `no_client`

Every design verb except `list_design_harnesses` refuses with
`no_client` when no client is attached (HTTP 403, one `no_client()` in
`verbs/design.rs`). It runs after the verb's argument checks, kill switch,
rate cap and harness lookup, so those refuse first.
`list_design_harnesses` still answers, with `mounted` and `ready` null.
The `request_frontend` seam now carries only `design.*` and `files.dirty`.

### Token lifecycle

One `RoomStore` observer sees every applied batch, whoever made it (an
agent verb, a client's `rooms_apply`, `RemoveRoom`), and revokes the
tokens of each room that holds a live token
(`Database::rooms_with_live_tokens`) and is not open in the store's
current rooms (archived or removed) through `revoke_agent_tokens(Some(room))`.
The observer keeps no state and does not trust the batch it is handed. A reopened room mints a fresh token at
its next spawn. The boot-time revoke of every token stays. One effect on
the caller: `authenticate` checks revoked before archived, so a call
with an archived room's token now gets 403 (revoked), where 410
(archived) was the answer before. 410 is left for a token that is still
active on an archived room.

### Client side

Rooms can now change under a client that did not ask for it.
`useRemoteRoomRepair.ts` (with `remoteRoomEffects.ts`) moves the active
room when a remote change archives it, and forgets per-harness client
state for harnesses that disappeared, which `closeRoomForAgent` and
`closeHarnessForAgent` used to do.

### Known limits

- Per-folder defaults are dropped for agent-created rooms. The folder's
  remembered kind and agent, and the custom branch-name template, live in
  webview localStorage and the daemon cannot read them. The daemon's
  per-kind default agent and the built-in `skein/{slug}` apply instead.
- One client seam. `has_client` means the daemon was given a
  `ClientRequests` and it reports itself attached; D4's "each attached
  client" is therefore one client until the transport work (#584, #585).
  In the app that is "at least one webview window exists", so with no
  window the design verbs refuse `no_client`, `files.dirty` is skipped
  and the daemon spawns a new harness itself. A window that exists but
  does not answer still times out or drops the request, a 409
  (unavailable).
- Two writers can still interleave with the verbs. A client's
  `rooms_apply` does not take `verb_lock`, and `create_room`'s open-room
  ceiling is checked on a snapshot taken before the lock.
- With no client attached nothing captures an opencode harness's session
  id: the capture is the webview's (`harnessEventsOpencode.ts`), reported
  through `harness_session_report`. Such a harness has no stored session
  to resume until a client has observed it.
- If a step after the worktree was cut fails, the worktree is left in
  place and the refusal says where it is.
- The new room has no `repoIdentity` until the next hydrate backfills it.
- The daemon builds room and harness ids, names and tab labels in Rust
  (ports of the webview's), so they must be kept in step with
  `data.tsx` and `harnessCreation.ts`.
- A harness spawned without a client has no view, so its output is
  dropped until one attaches (#584 adds the buffer).
- A queued first prompt is stored through the same mail path as
  `send_message` (it calls `notify_mail_changed`), so the daemon's
  delivery (#733) sends it when the harness reaches `waiting`, with no
  client attached. A Hermes harness reaches `waiting` only from a client's
  screen reading, so there the prompt waits for a client (#584).

## Slice 5 as built, part B (#733), and the deadline driver (#761)

Part B took the send gate off the wire. The daemon's gate was already the
only one that decided a send; what was left in the webview was a copy kept
for tooltips and the file drop, fed by eight extra fields on `PhaseView`.
Both are gone: the webview now asks the daemon. #761 replaced the 1 s tick
thread of slice 4 with a driver that sleeps until the machine has something
to do, so the daemon does no periodic work for an idle harness.

### What left the wire

`PhaseView` (`harness_phase/stream.rs`) carries only the display and
notification fields: `phase`, `phaseSince`, `spawnedAt`, `hasUserInput`,
`permissionTool`, `permissionAgentType`, `delegatedCount`, `lastTurnSignal`
and `lastSubmitAt`. The eight gate fields (`authoritative`, `adapterHeard`,
`adapterSilent`, `launchSignalAt`, `lastOutputAt`, `questionOpen`,
`delegationDeferredAt`, `injected`) are not serialized, and the webview
mirror (`harnessActivityTypes.ts`, `phaseMirror.ts`) has no field for them.
With `lastOutputAt` gone, PTY output alone emits no phase update, and the
throttle that held back an output-only change is deleted. The mirror no
longer stamps output either. `canSendPrompt`, `canInsertText`,
`launchReady.ts` and the webview's `atSafeStoppingPoint` are deleted.

`ClientPhaseInput` has eight variants left, each a fact only a client can
see:

| Variant | Why only a client knows |
| --- | --- |
| `input` | A keystroke (xterm's `onKey`) and whether the composer was empty |
| `muteInducedOutput` | Only the client knows it is about to cause a redraw |
| `screenReading` | Only the xterm buffer has the rendered Hermes screen |
| `hermesLaunchPoll` | It reads the same screen |
| `launchSignal` | The hook decision depends on shell-claim and session-follow state kept in the client |
| `sessionSwitched` | Same |
| `startFailed` | The client holds the agent verdict check |
| `restartRequested` | The client decides to restart |

`promptSubmitted` and `recoverUnheardSilence` are gone. The daemon writes
the paste itself, so `prompt_delivery/daemon_env.rs` calls
`PhaseService::prompt_submitted` and `recover_unheard_silence` directly.

### The gate check

`harness_gate_check {harnessId, body, mode}` is a Tauri command in
`app/src-tauri/src/commands/delivery.rs`. `mode` is `"send"` or `"insert"`.
It goes through `DeliveryHandle::check` to the worker, which asks
`gate.rs`: `can_send` for `send`, and the new `can_insert` for `insert`.
`insert` is looser: it needs a terminal and a live PTY with a phase record,
and refuses a permission dialog and a `spawning` or `exited` harness, but it
has no settling, question or paste-mode check, and it allows `running`,
`idle` and `waiting`. The check is read-only. It writes nothing to the PTY,
arms no timer and records nothing; a `send` check answers `busy` while a
prompt is in flight for the harness. A worker
that does not answer in time reads as `busy` or `not_ready`.

A tooltip needs a synchronous answer, so `sendGateHint.ts` keeps the last
daemon answer and `useSendGateHint.ts` wraps it. The only body-dependent
rule is that a multi-line body needs paste mode, so each refresh asks twice
(a one-line and a two-line probe) and `get` picks by newline. It refreshes
on every phase-mirror change for the harness. While a refusal clears by
time (`settling`, `busy`) it asks again every 2 s, and while any other
refusal stands every 5 s, because the facts behind it are no longer on the
wire. An `ok` answer does not poll. The call helper is `gateCheck.ts`.

The file drop (`terminalDrop.ts`, `useTerminalDrop.ts`) shows its local
answer at once and asks the daemon's `insert` answer once per drag. An
answer that lands after the drag ended is dropped. The drop itself goes
through `insertText` (`harnessInputSend.ts`), and the daemon's gate decides
at that moment too.

### The two substitutes for `authoritative`

Two webview readers used `authoritative`. Both now use what is still on the
wire, with a small change in behaviour.

- The control centre's last-activity stamp
  (`app/src/controlCenter/useControlCenterData.ts`) keys on
  `lastTurnSignal`. A harness that has had a turn signal uses the
  signal's time and `phaseSince`. One that has not uses `spawnedAt` (and
  `phaseSince` once exited). So an authoritative harness with no turn signal
  yet shows its spawn time, where it used `phaseSince` before. A harness that
  lost authority after a turn signal still uses `phaseSince`.
- `screenPhaseTick.ts` forwards screen readings for every running or
  waiting harness. The daemon ignores a reading for an authoritative one,
  so the extra reports cost a message and change nothing.

### Mail facts for the supervisor

The supervisor's `mail_held` invariant now gets facts. The delivery worker
publishes the last nudge time and the last refusal into `Shared`
(`prompt_delivery/shared.rs`, `MailFacts`). The facts closure in `daemon.rs`
adds a fresh unread count for each harness in `waiting`, through
`mail_state_for` in `prompt_delivery/supervisor_facts.rs`. The count is read
at the time, so a harness that has read its mail does not look held. For any
other phase the invariant cannot fire, so nothing is read. A failed unread
lookup gives no facts, and the supervisor stays silent.

### The deadline driver

`PhaseMachine::next_deadline(now)` (`harness_phase/deadline.rs`) is the
earliest instant at which `tick` would change any state, assuming no input
arrives first. `harness_deadline` is the same for one harness. It mirrors
`tick`, `tick_work` and the screen rule branch for branch. The contract:

- Soundness: if it returns `None` or a time after `t`, a tick at any
  instant up to `t` changes nothing observable.
- Liveness: if a tick at `d` would change something and no input arrives,
  it returns a time at or before `d`.

A value at or before `now` means tick now. That happens when a deadline has
passed, when an armed deferral with no outstanding work has no settle mark
yet (the tick stamps it), when a stale settle mark has to be cleared, and
when a screen step is due. Any input can move the answer earlier, so the
driver asks again after each one.

`tick` is safe at arbitrary instants. The screen rule counts samples, not
time, so `tick_screen_gated` steps it at most once per `TICK_INTERVAL_MS`
(1 s) per harness and reuses the last verdict in between, except that a
gated tick also counts the harness as claimed when the pending step would
claim it (a reading that arrived since the last step), so L2a/L2b cannot fire
ahead of a step the old 1 Hz tick would have taken first; the deadline then
reports the step's instant, not the L2 one. That constant is now only the
sampling gate, not how often the tick runs.

`harness_phase/driver.rs` runs two threads, both holding a `Weak` to the
service. `skein-phase-deadline` finds the earliest deadline under the lock,
ticks if it is due, and otherwise sleeps on a condvar until it (a sleep is
cut to 30 s and then planned again, since a monotonic clock may not count
suspended time). With no deadline pending it waits for a wake. It records the
instant it sleeps until in `driver_armed`, under the lock. An input that
creates an earlier deadline wakes it: `PhaseService::with_for` checks only
the touched harness's `harness_deadline` against `driver_armed`, and only
while the driver sleeps. A deadline that moves later needs no wake; the
driver wakes at the stale instant, finds nothing due and plans again. The
cost on the PTY-output path, which runs through `with_for` on every chunk,
is one per-harness deadline computation under a lock the call already holds,
and no whole-machine scan. A call that names no harness (`with`) does scan
the whole machine. A deadline that is still due after three passes in a row
is logged once and the driver backs off for 1 s; a panic is logged and also
backs off. Registry changes (subagents, background tasks) are marked when
the event arrives, so they reach the stream without a periodic sweep.
`with_for` also marks the touched harness whenever its record differs from
the last view sent, which covers a display field that changes with no phase
transition (`lastTurnSignal`, `delegatedCount`, `lastSubmitAt`,
`hasUserInput`). A tick pass and a supervisor pass each sweep every harness
once.

Both threads end when the service is dropped: `Drop` closes the shared
`Wake`, which both wait on, so neither polls to find out.

`skein-phase-supervisor` runs the supervisor every `SUPERVISE_INTERVAL_MS`
(5 s), with facts gathered outside the lock by the closure `daemon.rs`
passes (`start_phase_driver`). 5 s is safe because the supervisor compares
timestamps against `now` and keeps no per-pass count, so its cadence adds
detection latency and nothing else. It still divides the 15 s transcript
sample gate and the 30 s recovery throttle. The worst-case latency of its
two repairs grows: the authority regrant from about 6-7 s to about 10-15 s,
and the stuck-waiting repair from about 21 s to about 25-30 s. A repair can
create a deadline, so the supervisor pass goes through `with`, which wakes
the driver for it.

```mermaid
flowchart LR
    IN["Inputs: PTY output, adapter events, client inputs"]
    SVC["PhaseService lock and machine"]
    CHK["Deadline check, touched harness"]
    DRV["skein-phase-deadline"]
    SUP["skein-phase-supervisor"]
    FAC["Facts closure in daemon.rs"]
    ATT["Live attaches, transcript samples"]
    DEL["Delivery worker, mail facts"]
    OUT["Output thread"]
    EV["skein://harness-phase"]
    IN -->|"1 each input"| SVC
    SVC -->|"2 harness_deadline"| CHK
    CHK -->|"3 earlier than armed: poke"| DRV
    DRV -->|"4 sleep to deadline, then tick"| SVC
    ATT -->|"5 facts"| FAC
    DEL -->|"5 facts"| FAC
    FAC -->|"6 every 5 s"| SUP
    SUP -->|"7 supervise"| SVC
    SVC -->|"8 PhaseUpdate"| OUT
    OUT -->|"9 emit"| EV
```

Figure 14: what runs the phase machine after #761. Renders section "Slice 5
as built, part B (#733), and the deadline driver (#761)" and
crates/skein-daemon/src/harness_phase/driver.rs and deadline.rs; the text is
authoritative (non-normative).

1. Every input takes the service lock through `with_for` (one harness) or
   `with` (none named): PTY output and exit, adapter events and client
   inputs.
2. After the input, and only while the driver sleeps, the service computes
   that harness's `harness_deadline`.
3. If it is earlier than the instant the driver sleeps until
   (`driver_armed`), the service pokes the driver.
4. The driver sleeps until the earliest deadline, then ticks the machine
   under the lock. A tick that changes a harness leaves a `PhaseUpdate`.
5. The facts closure collects what only the daemon can see: which adapters
   are attached, the Claude transcript samples, and the mail facts the
   delivery worker published.
6. The supervisor thread calls the closure every 5 s, outside the lock.
7. It runs the supervisor under the lock. A repair it makes can create a
   deadline, which wakes the driver.
8. Each call that changed a harness hands a `PhaseUpdate` to the output
   thread, under the lock and in order.
9. The output thread writes the `harness_events` rows, then emits
   `skein://harness-phase`.

### Known limits

- The send hint can be up to one poll interval stale (2 s or 5 s while
  refused, and until the next phase-mirror change otherwise). Before its
  first answer it reads as allowed. The daemon decides at click time, so a
  stale hint never sends anything it would not otherwise.
- `at_safe_stopping_point` in `harness_phase/machine.rs` is now used only by
  tests.
- An off-grid screen reading may be sampled up to a second sooner than under
  the old tick, because the gate counts from the last step, not from a fixed
  second boundary.
- `mail_held` reports (a debug-level log, no repair) for any waiting harness
  with unread mail and no nudge since it started waiting, including mail the
  worker will never nudge (the `mail` tool group switched off, a kind that
  cannot receive nudges).
- Every PTY chunk recomputes that one harness's deadline while the driver
  sleeps (one prompt-pattern match over the tail), instead of nothing per
  chunk under the old tick.

## What #583 assumes of #584 and #585

Not designed here. #583 assumes:

- An event stream with a sequence number, so a client can resume from
  the last event it saw. Slice 1's change events and slice 4's phase
  events ride on it.
- PTY attach with a snapshot and a ring buffer. #583 only defines
  "detach does not kill".
- Daemon-host paths: state, logs and settings live on the daemon's
  host (the paths seam).
- N clients. Slice 1's mutations must be safe for two writers; the
  client-only inputs of D2 must name the client they came from.

## Risks

- **Frontend regressions with thin coverage.** Nearly every shipped
  regression has lived in the frontend. Mitigation: state first, each
  slice ships alone, no visible change in attached mode.
- **Phase-machine port drift.** Two implementations can disagree.
  Mitigation: ported vitest tables as the spec, then a shadow run that
  logs every divergence before the flip.
- **ConPTY cursor-query with no terminal.** Resolved in slice 3. While
  no view is attached the daemon answers `ESC[6n` with `ESC[1;1R`
  itself (`pty/sink_slot.rs`); a test with a real child on Windows
  (`pty/sink_pty_tests.rs`) shows output arriving once a view attaches.
  See "Slice 3 as built". On the raw path on Windows the slot answers
  ConPTY's startup query itself whether or not a view is attached and
  strips it from the stream (#850); later queries keep this rule. See
  "Startup cursor query (#850)".
- **Hermes screen phase.** Without a client it reads `unknown` until
  #584's headless emulator exists. A known limit.
- **localStorage defaults migration.** `defaultAgents` moves to
  daemon settings. A one-time import must not overwrite a value the
  daemon already has, and must not lose one the user set.
- **Two writers during the slice 1 transition.** Resolved in slice 1.
  `db_save_rooms` is removed, so the client cannot write rows. Every
  write goes through the daemon's `RoomStore`, which writes per row.
  `Database::save_all` is left for migration and tests only.
- **Post-exit shell unattended.** Resolved in slice 3 by policy (D5a
  below): a harness that exits stays exited and the daemon starts
  nothing. The post-exit shell starts only when a view asks, so
  `opencodeShellFollow.ts` stays a client concern.
- **File-size limits.** New Rust files aim for 600 lines or fewer
  (CLAUDE.md). The phase machine port must be split by concern across
  several files and a sibling `tests.rs`.

## Acceptance mapping

| #583 acceptance item | Satisfied by |
| --- | --- |
| Attached mode: the app no longer builds argv or allocates ports | Slice 2 |
| Attached mode: the app no longer writes `harness_events` rows (the daemon does; `harness_actions` rows move in slice 3) | Slice 4 (with slice 3 for actions) |
| A no-client test creates a room, spawns a harness through the daemon API, and the phase and `harness_events` rows update | Slices 3 and 4 together (slice 3: `harness_actions` rows, tested by `harness_runner/tests/acceptance.rs`; slice 4: phase and transition log; room creation: slice 1; verbs: slice 6) |
| Two simulated clients write different rooms without erasing each other | Slice 1 |
| `cargo test --workspace`, `cargo test --manifest-path app/src-tauri/Cargo.toml`, `cd app && npm test` pass | Every slice |
| No change in what the user sees in attached mode | Every slice; slice 4's shadow run guards the flip |

The scope items map as follows: room persistence to slice 1; argv and
port to slice 2; action logging to slice 3; the transition log and
phase logic to slice 4; mail delivery to slice 5; agent API verbs and
token lifetime to slice 6. The scope item "daemon-host probes stay on
the daemon" needs no move: they already live in skein-daemon, and
slice 2 preserves them (its argv builder uses them).

## Child issue drafts

These are drafts. They are NOT filed. Sibling slices are referred to
as "slice N".

### Draft 1: skeind P2a-1: per-room mutations, daemon owns records

Part of #583. Depends on: #582.

**Why.** `db_save_rooms` wipes and re-inserts every room, so a second
client erases the first's rooms. A daemon with N clients needs
per-room writes.

**Scope.**
- Per-room and per-harness mutation commands in the daemon.
- Change events the client applies; `useRoomsStore` becomes a
  subscriber.
- Keep quarantine, snapshots and the structural-versus-debounced
  distinction as daemon behaviour.
- `save_all` kept only for migration.

**Out of scope.** Argv and spawn (slice 2, slice 3). The socket (#584).

**Acceptance.**
- Two simulated clients write different rooms without erasing each
  other.
- The #167 safety properties still have tests.
- No change in what the user sees.
- `cargo test --workspace`, `cargo test --manifest-path
  app/src-tauri/Cargo.toml` and `cd app && npm test` pass.

### Draft 2: skeind P2a-2: argv, ports and spawn defaults in the daemon

Part of #583. Depends on: slice 1.

**Why.** Argv, the opencode port and the defaults feeding them are
built in the frontend with the client's notion of platform. The daemon
must build them for its own host.

**Scope.**
- Port `cmdForKind`, `resumeCmd`, `withResumeCmds`,
  `unarchiveRoomTransform`, `remoteArgv` and `validateAgent` to Rust.
- Move `defaultAgents`, default shell and default cwd into daemon
  settings, with a one-time import from localStorage.
- Allocate the opencode port and own the sidecar at spawn.
- Stays as is: the daemon-host probes (login-shell probe, program
  resolution, agent enumeration, CLI version probe, the #565 login
  env, loopback in `NO_PROXY`) already live in skein-daemon. The new
  argv builder uses them.

**Out of scope.** Spawn and stop ownership (slice 3).

**Acceptance.**
- The app no longer builds argv or calls `pick_free_port`.
- The Rust argv tests cover every kind, resume and `--agent`.
- The localStorage import runs once and does not overwrite.
- The three test commands pass.

### Draft 3: skeind P2a-3: daemon-initiated spawn and stop

Part of #583. Depends on: slice 1, slice 2.

**Why.** Spawn happens in a React mount effect and unmount kills the
PTY, so no harness can outlive a terminal view.

**Scope.**
- `ensure_running(harness)` and explicit `stop_harness`.
- Unmounting a terminal detaches; it does not kill.
- The daemon attaches the L2c adapters and writes the
  `harness_actions` rows. The transition log (`harness_events`) stays
  with the phase machine and moves in slice 4.
- Boot resume (probes, stale-session drop, repo-identity gate) moves
  to daemon start.
- Sink contract: detach does not kill. Buffering and snapshots stay
  with #584.
- A daemon-side answer to the ConPTY cursor query (unproven).
- Post-exit shell policy.

**Out of scope.** Ring buffer and snapshots (#584).

**Acceptance.**
- A test starts the daemon with no client, creates a room, spawns a
  harness through the daemon API, and `harness_actions` rows appear.
- Closing a terminal view leaves the PTY running.
- The app no longer calls `db_record_harness_action`.
- The three test commands pass.

### Draft 4: skeind P2a-4: phase machine in Rust

Part of #583. Depends on: slice 3.

**Why.** The phase machine is the largest piece of lifecycle logic
still in the webview, and #587 needs it in the daemon.

**Scope.**
- Port the vitest tables to Rust tests first.
- Port the machine, deferral, registries, watchdogs, ceilings and
  supervisor invariants.
- Client-to-daemon inputs: decisive input with the empty-composer
  flag, focus mute, Hermes screen phase.
- Move the transition log (`harness_events`, today
  `useTransitionLog.ts`) into the daemon, written on each transition.
- Phase stream to clients; delete the `harness_phases` round trip.
- Shadow run with divergence logging, then flip, then delete the
  TypeScript machine.

**Out of scope.** Mail delivery (slice 5). A headless emulator (#584).

**Acceptance.**
- Ported tables pass in Rust.
- The shadow run logs no unexplained divergence before the flip.
- A no-client test shows the phase updating and `harness_events`
  rows written by the daemon.
- The app no longer writes `harness_events` rows.
- The three test commands pass.

### Draft 5: skeind P2a-5: mail and nudge delivery in the daemon

Part of #583. Depends on: slice 4.

**Why.** Delivery pastes through xterm `term.paste()`, so mail to a
waiting harness stops when no client is open.

**Scope.**
- Move the #238 / #381 gate and held-mail logic to the daemon.
- Bracketed-paste write through the daemon's PTY writer.

**Out of scope.** Approval queue and push (#587).

**Acceptance.**
- A no-client test delivers mail to a waiting harness.
- Held mail goes out on the transition to waiting.
- The three test commands pass.

### Draft 6: skeind P2a-6: client-less agent verbs and token policy

Part of #583. Depends on: slice 1, slice 3, slice 4.

**Why.** `create_room`, `open_harness`, `close_harness` and
`close_room` ask the webview, so an unattended director gets
"unavailable". Tokens are revoked only at daemon start.

**Scope.**
- Execute the four verbs in the daemon over slice 1 and slice 3.
- Read phases from the daemon's machine.
- `no_client` refusal for design verbs and the native screenshot.
- `close_harness` asks each attached client about dirty Files
  buffers; no client means proceed.
- Per-room token revoke on archive and close (D1).

**Out of scope.** Changing which verbs are refused by name.

**Acceptance.**
- With no client, the four verbs work and design verbs return
  `no_client`.
- Archiving a room invalidates its token; reopening mints a new one.
- The three test commands pass.
