# room_store

The daemon's in-memory, authoritative copy of the room records (#729), and the only
writer of them. Clients send `RoomCommand`s; the store applies them in order, writes
rows and broadcasts `skein://rooms-changed`. Rooms are one sqlite row each (table
`sessions`, a legacy name), the whole `Room` as camelCase JSON.

`commands.rs` = the client intent path (`execute`), `edit.rs` / `edit_room.rs` = the
daemon's field-level edits, `normalize.rs` = first load, `persist.rs` /
`structural.rs` = when to write. Lock order: store lock, then db lock, never the
reverse; events are emitted under the store lock so they leave in order.

## Writes

- Only changed rows are written (`Database::write_room_rows`), never wipe and
  re-insert. `save_all` is for migration and tests.
- **Structural** changes (which rooms and harnesses exist, order, ids, names,
  archived, retired, cwd, repoRoot, branch, attribution, and the harness fields the
  spawn or runner reads: see `structural.rs`) are written at once, because other code
  reads the persisted rows. Everything else is debounced 500 ms, at most 2 s (#594),
  and flushed by `rooms_flush` (window close, quit, update, page hide).
- Every write is a room command or a daemon field-level edit. Do not re-add a
  client "apply these rooms" request (removed #970) or an optimistic client echo
  (#758): clients are a projection of the load plus `rooms-changed`.
- `rooms-changed` carries the event seq, and the load returns the seq its rooms are
  valid at; a client drops events at or below it (#757).

## Daemon-owned fields

`PatchRoom` / `PatchHarness` refuse them (`owned_field`):

| Field | Written by |
| --- | --- |
| `sessionId`, `opencodeVersion` | daemon field edit; the client reports what it saw through `harness_session_report`, origin `daemon-session` (#755); `SetShellClaim` sets `sessionId` |
| `desiredRun` (absent = running), `restartGen` (absent = 0) | `RestartHarness` (bumps gen, clears `launch` and `shellClaim`, sets running), `SetHarnessRun`, `StartShell` (#759) |
| `launch`, `shellClaim` | `StartShell`, `SetShellClaim` (refused `not_in_shell` outside shell mode), `ReleaseShellClaim`, `RestartHarness`, `SetHarnessFrontEnd`, first-load normalisation, unarchive (#758) |
| `frontEnd` (absent = PTY) | `SetHarnessFrontEnd` only (#937) |
| `lastSize` | the runner (#842) |
| `sessionOptions` | structured mode, on a confirmed pick (#963) |
| `gate`, `repoRoot`, `repoIdentity` | `room_gate/`, origin `daemon-gate` (#842); a client sets the last two only in `CreateRoom`'s record and `RepointRoom` |
| `revision` | the store |
| `kind`, `id` | set when the record is created |

A new record (`CreateRoom`, `AddHarness`) has run state, front end, claim, size and
options cleared (`clear_daemon_owned`); `sessionId` and `launch` are kept.

## Revision and refusals (#756)

- Every write path bumps `Room.revision` once per touched room per batch. A client
  value is ignored; a new room starts at 1.
- Only the two patch commands carry `expectedRevision`: stale is refused
  `stale_revision`, never merged. Other intents carry none.
- Ids: a harness id is taken if ANY room has it (`exists`), because the runner keys
  processes by harness id alone. `DeleteRoom` and retiring need an archived room.
- `UnarchiveRoom` also clears `retired` and `closedBy` and returns shell harnesses
  to their tool.

## Adding a field to Room or Harness

1. `#[serde(default)]` or `Option` (#167).
2. Add it to the struct in `skein-proto/src/rooms.rs`. Why both matter:
   `crates/skein-proto/CLAUDE.md`, "Persisted Room and Harness records".
3. Add the wire name to `ROOM_KEYS` / `HARNESS_KEYS` in `commands.rs`
   (`tests/patches.rs` checks), and to `OWNED_*_KEYS` if the daemon owns it.
4. If another reader needs it on disk at once, add it to `structural.rs`.

## Loading (#167 hardening)

- A load first persists anything dirty, under the store lock, so it cannot overwrite
  a mutation. The store refuses every command before a successful load.
- Unparseable rows move to `sessions_quarantine`, never dropped. A failed load
  installs no rooms. The `skein.db.bak` / `.bak.1` snapshots rotate on the first
  clean non-empty load of the process (`db/snapshots.rs`, `rooms.rs`).
- **First fill only** (`load_with` -> `normalize_loaded`, #785), all rooms, archived
  too: a Claude, opencode or Hermes harness left in the post-exit shell goes back to
  its tool (`launch`, `shellClaim` cleared, `sessionId` kept; also the pre-#752 shell
  argv in `cmd`); stray shell claims are cleared; `--port`, `--hostname`,
  `--continue` are stripped from legacy opencode `cmd` (#754). No event, no revision
  bump, no session probe (the spawn probes). Later loads never normalise, so a
  `StartShell` shell survives a reload.
- There is no boot preparation pass with its own barrier or plan (removed, #785).
- `RoomsLoader` (`../rooms_load.rs`) pokes the runner's worker after every
  successful load, also with zero rooms.

## Observers

`observe` callbacks run after the lock is released, on the applying thread; they may
call `execute` (they then run again, so they must converge), and two applies can run
them in either order. The runner and token revocation hang off this.

## Retired rooms (#417)

`retired` (epoch ms, archived rooms only) means history: hidden from Reopen unless
"Show retired", never matched by open-from-outside, flagged by
`find_rooms_for_path` (`../agent_api/CLAUDE.md`). The row stays, so the orphan
sweep (`db/sweep.rs`, #237) keeps its history; only Delete forever removes it.

History and reasons: `docs/skeind-p2-design.md`.
