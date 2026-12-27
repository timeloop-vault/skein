# harness_runner

The daemon starts and stops harnesses itself (#731), with or without a client. PTY
work is in `../pty/`, argv derivation in `../harness_argv/`.

## Lifecycle

- `ensure_running` spawns from the stored record (or reuses the process) and attaches
  the adapters. Claude, opencode and Hermes argv is DERIVED from the record at spawn
  (#752); a plain shell, gh-copilot and shell mode spawn the stored argv (`remote`:
  built from `Harness.remote`, else `cmd`). A record with no `cmd` is refused `NoCmd`
  for every kind. The resulting session id is written back. A structured harness is
  refused `structured` (#937).
- A view going away (`detach_view`) never kills. A process stops only when its record
  is removed, its room archived, `desiredRun` set to stopped, on `harness_stop`, or
  at shutdown.
- A process that exits on its own stays exited at an unchanged spec; nothing is
  started in its place.
- **Two-way reconcile (#759, `desired.rs`):** the record's `RunSpec` (`restartGen`,
  launch mode, structured) is compared with the last start ATTEMPT. A wanted harness
  is started, or restarted once on a changed spec. Restart = the `RestartHarness`
  command, not a kill and respawn by the client.
- At daemon start (`Daemon::start_rooms`, no client needed) and after later loads,
  every open, ungated room's wanted harnesses are started at the record's
  `lastSize`, else 24x80.
- A clean stop (`shutdown.rs`, #798) writes no record; after `begin_shutdown`
  nothing starts.

## Structured sessions and the agent check

- Read `../structured/CLAUDE.md` and `docs/structured-mode.md` before changing `structured*.rs`.
- Folder trust is checked before **every** structured start (#1094, #1120).
- Saved options (#963): only `model` and `effort`, in the daemon-owned `Harness.sessionOptions`,
  set again at each start; other picks are session-only and every start returns to mode Manual.
  A saved option never fails a start.
- A view's Claude-events detach (`release_events`) keeps the adapters of a running structured
  session: it has no PTY entry.
- A dead Claude Code under a live adapter is detected below the launcher seam
  (`../structured/`, `Core` and `Handler`); the runner's fakes do not exercise the detection.
  What follows is here and tested with fakes: closing the open turns (every end but a stop,
  `structured_hooks.rs`),
  the not-running answer (`structured_config.rs`), keeping saved options
  (`structured_options.rs`). Stop and restart close the hooks first, so a late end or a
  failed send reports nothing.
- A stored agent that the CLI no longer lists is refused on the reconcile's **first** start only;
  the daemon does not check a view's ensure (the app does). A degraded listing never blocks.

## Locks (a deadlock waits here)

- `spawns`: one gate per harness, held by `ensure_running`, `stop_harness`,
  `release_events`, so a stop cannot slip between a spawn and its entry.
- `entries`: held only for map reads and writes, never across a kill, spawn or store
  call.
- A structured session's hooks: `closed` -> `open_turns` -> stream lock, in that order.
  `entries` is released before `closed` is taken (`ended` takes `entries` under `closed`).
- `reconcile` runs from the room store's observer and takes only `entries`, never a
  gate: a spawn's own record write-back re-enters the observer on the gate-holding
  thread. What it misses, `ensure_running` repairs by re-checking records after the
  spawn (`refusal.rs`).
- Stops are synchronous on the observer thread; starts run on
  `skein-runner-reconcile` because a start takes seconds.

## Details

- opencode v1 port is picked at spawn (#754, `gates.rs`, `PortPicker`), reported in
  the spawn result (`opencodePort`) and kept in the running entry. A failed pick
  spawns without `--port`. A v2 spawn runs a sidecar and drops the picked port.
- A failed session probe reads as unknown, never "exists" (#846): a PTY spawn emits no
  resume flag without proof. A structured start still loads the stored id (#1156), since
  a new session's id would overwrite it; only `Missing` opens one, and a refused load
  fails the start.
- Refusal `code` strings are a wire contract.
- `lastSize` (`view_size.rs`, #842): only the size owner's applied size is noted; the
  worker writes it, at most once per 2 s per harness; the last size always lands.
- `skein://harness-started` (#842, #974, `started.rs`): once per NEW PTY process or
  structured session (`roomId`, `harnessId`, `start` fresh | resumed | shell,
  `initiator` view | reconcile | agent, `sessionId`, `sessionDropped`). `resumed`
  only when the argv resumes, or the adapter loaded the stored session id as asked.
  None for an attach, a refused or failed start, or an ensure of a running session.
  No consumer yet.
- `client_input.rs` validates the two phase inputs that name a harness
  (`StartFailed`, `RestartRequested`): stored harness only, under the STORED room id.
- `set_output_tap` feeds prompt delivery.

Design: `docs/skeind-p2-design.md`, "Slice 3 as built (#731)" and "Desired run state
and two-way reconcile (#759)".
