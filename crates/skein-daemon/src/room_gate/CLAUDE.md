# room_gate

The daemon's verdict on a room's folder (#842): is it there, and is it still the
repository the room was made for (#164, #418)? It reads disk and git only, stores
`Room.gate` (`missingFolder` | `repoMismatch`, absent = not gated) and backfills
`repoRoot` / `repoIdentity`. Clients only render the verdict.

`evaluate_room` takes no lock (blocking: call it outside every lock);
`apply_verdict(s)` writes it with a field-level edit, dropping a verdict whose room
changed cwd, archived state or identity meanwhile. `actions.rs` = `recheck_gate`,
`confirm_same_repo`.

## Rules

- The gate is a record of the last look. Enforcement is the spawn's own check
  (`SpawnPlan::from_record`); `start_wanted` also skips a gated room.
- Folder missing = gone or not a directory (`folder_state`, shared with the spawn).
  Any other filesystem error is unknown: the stored gate is left as it is.
- **Identity** = root commits of a first-parent walk of HEAD (`originUrl` is display
  only, never compared). `unknown` if nothing stored, folder missing or repo
  shallow. `mismatch` if the folder is no repo, has no commits, or the root sets are
  disjoint.
- Identity is stored only from a non-shallow repo with a root commit (a shallow
  clone's root is a graft boundary).
- `repoRoot` (the room group key, #76) changes only when the repo is verified the
  same (or the room had none), and is never cleared: a room whose folder vanishes
  keeps its group (#164).
- An archived room is never gated but still gets the backfill.

## When it runs

In the runner's reconcile worker (open rooms before the start pass, archived after):
all rooms after a rooms load, otherwise rooms whose folder or archived state changed
(create, unarchive, repoint). Also when a spawn (PTY or structured) is refused for
the folder (`harness_runner/refusal.rs`), and on the `rooms` requests `recheckGate`
(sent on active-room change) and `confirmSameRepo` ("It's the same repo": stores the
folder's identity; refused `not_storable` / `folder_missing` / `unknown_room`).

## Who else looks

Open-from-outside (app) and `find_rooms_for_path` (`agent_api/`) read the disk
themselves. The webview pauses review discovery while a room is gated
(`app/src/review/CLAUDE.md`).

## Known limits

- A HEAD moved to an orphan branch, or rewritten history, can read as a mismatch;
  `confirmSameRepo` resolves it.
- A room made in a folder that is not yet a repo gets its identity at the next
  launch.
