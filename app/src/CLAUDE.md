# app/src

The React + strict TypeScript UI. It draws what skeind reports and sends
commands back; the daemon owns rooms, PTYs, phase and delivery.

New suites are `src/**/*.test.ts`, node environment, no DOM: put logic in pure
modules (not `App.tsx`) so it can be tested.

## Rules that cut across the folder

### Daemon-qualified keys (#986)
- Two daemons can hold the same room and harness ids. The webview keys by
  `RoomKey` / `HarnessKey` (`<daemonId>/<id>`, `daemonKeys.ts`). There is no
  "local" value: the local daemon is keyed by its own id (`localDaemon.ts`).
- The client `Room` / `Harness` keep the bare wire `id` and gain `key` (`Room`
  also `daemon`). A key never goes to the daemon: build records for commands
  through `roomKeys.ts`, and pass `daemon` on room-, harness- and folder-bound
  calls.
- `harnessKey` throws on an empty id. A room with no harnesses has
  `activeHarnessId === ""`: use `activeHarnessKeyOf`.
- An event with no `daemon` is dropped (`harnessKeyOfEvent`, the projections).

### Rooms state is a pure projection (#758)
- State = the `db_load_rooms` snapshot + `skein://rooms-changed`, nothing else.
  Every write is a room command (`rooms_execute`, `roomCommands.ts`). No
  optimistic echo, no client-side merge or rebase (that sync was removed; do not
  bring it back). Only `useRoomsHydrate.ts`, `useRoomsProjection.ts` and
  `useHostRooms.ts` call `setRooms`.
- One slot per daemon (hydrating flag, queue, seq watermark; a seq is per
  daemon). Events queue only between that daemon's `begin` and `finish`; events
  at or below the load's seq are dropped, and later ones apply in arrival order
  (the projection does not sort by seq). `replace(daemon, rooms)` swaps one
  daemon's rooms (stubs or none) and closes its slot; `setHostOrder` keeps
  local rooms first, then hosts in list order.
- #167: rooms are not installed until a load succeeds; a failed load shows a
  retry card.
- The daemon debounces some writes; `roomsFlush.ts` (`rooms_flush`) forces them
  on window close, Cmd+Q, updater install and page hide (#594).
- `cmd` is sent only inside the new record of `AddHarness` / `CreateRoom`
  (#754), and must be there: the spawn refuses a record without one, for every
  kind. Reopen sends `UnarchiveRoom`; the daemon derives the argv, so there is
  no client resume rewrite (#758).
- Because state lags a command:
  - `requestedActiveHarness.ts`: the last active harness ASKED for, never
    rendered (3 s expiry). Switch skip, Mod+Tab and the on-view badge clear
    read it first.
  - `todos/todoWrites.ts`: todos are a whole-list `PatchRoom`, so writes go
    through a per-room serial queue that waits (3 s max) for state to show each
    list, else the second write clobbers the first. A queued write for a host
    that went offline is dropped, not sent.
  - `patchRoom` / `patchHarness` (`roomPatch.ts`) retry `stale_revision` with
    the revision from `rooms_list`.
- `Room.gate` is the daemon's verdict; `roomGate.ts` (`gatedRooms`) only derives
  the missing-folder and repo-mismatch sets and sends `rooms_recheck_gate` /
  `rooms_confirm_same_repo`. The webview decides neither verdict (#842); the
  recheck is sent on active-room change. A mismatched room (#418) renders
  `RepoMismatchCard` instead of `HarnessColumn` (retire, repoint, "it's the
  same repo").
- `prefsKeyMigration.ts` rewrites bare ids in persisted prefs to local keys at
  boot, before render. Per entry and idempotent, no done-marker: it is skipped
  while the local daemon's id is unknown and must be able to run at a later boot.
- Cost and token totals come only from the daemon's `telemetry.rollup`
  (`telemetry_rollup`); never aggregate them in TypeScript (#344; skein-daemon's
  `src/db/CLAUDE.md`, "Telemetry roll-up").

### The daemon decides phase and the send gate
- `harnessActivity.ts` is a MIRROR of phase (`phaseMirror.ts` holds the latest
  `skein://harness-phase` per `HarnessKey`, by seq), not a machine (#732). Do
  not derive phase or deferral in TS; see skein-daemon's `harness_phase/`. Only
  client-only inputs go back (`phaseInput.ts`, `harness_phase_input`). Badges,
  toasts and OS notifications stay here, driven by the mirrored transitions.
  Running with work outstanding is labelled "delegating · N agents"
  (`backgroundTaskLabels.ts`). A `delegation-ceiling` or `work-watchdog` flush
  never claims anything finished: its notice says only "N background tasks still
  running", if any (`waitingNote`, `harnessActivityLabels.ts`).
- The webview writes no prompt bytes (#733). `sendPrompt` / `deliverMailNow`
  ask the daemon; the gate is `prompt_delivery/gate.rs`. There is no webview
  gate: `harness_gate_check` (`gateCheck.ts`, `sendGateHint.ts`) only answers
  tooltips and the file drop. Do not re-derive its rules.

### Harness kinds
- Branch on `HARNESS_KINDS[kind].capabilities` (`data.tsx`: pty, resume,
  notify, agents, agentSwitchable, submitRetry, imagePaste, opensClickedLinks,
  bracketedPasteRequired, localPaths), not on kind strings. Gate every agent
  path on `capabilities.agents` (#247): `copilot` has no agent concept.
- A skein-proto Rust test parses `data.tsx` and `harnessTypes.ts`. A kind or a
  mirrored field (`submitRetry`, ...) changes on both sides. `submitRetry` and
  `bracketedPasteRequired` are read by the daemon.
- Harness argv is built by the daemon from the harness RECORD at spawn
  (`harness_argv/`, #752), never by matching a previous argv (that was
  #153/#170). `harnessCmd.ts` is only `isOpencodeV2` and the Hermes profile constant.

### Unsaved Files buffers
- Buffer text lives only in memory until saved. EVERY destroy path (close
  harness, close room, close window, quit, update install/restart) must consult
  `filesRegistry` (`exitGuard.ts` for process exit). A new destroy path too.

### Shortcuts
- Only through the `BINDINGS` table in `shortcuts.ts` (one platform-agnostic
  table, #151). `LiveTerminal` swallows them with `isAppShortcut`.

### Offline hosts
- A room of a host that is not connected is a cached stub: send no command and
  make no read for it, sign-off included (`hosts/CLAUDE.md`).
- Unmount cleanup calls (watch stop, detach) go through
  `quietWhenDaemonGone` (`daemonGone.ts`).

## Module map

### App shell
`App.tsx` is hook wiring and layout; state and effects live in `use*.ts`
(`useRoomsStore` split into hydrate / archive / repo identity, #459;
`useHarness*`, `useRoomStripNav`, `useKeyboardShortcuts`, `useAppSettings`).

### Rooms
- `roomsProjection.ts` (pure), `useRoomsProjection.ts` (listener, page-hide
  flush), `useHostRooms.ts`, `roomChanges.ts`, `roomsWire.ts`.
- Command builders: `roomLifecycleCommands.ts`, `harnessLifecycleCommands.ts`,
  `viewFieldWrites.ts` (badge and attention marks), `*Reorder.ts`.
- `roomCreateTarget.ts`: a new room goes to the active room's daemon, else the
  local one; local too when that host is not live (#989) or the folder came
  from open-from-outside (#991). The New room form owns its target
  (`initialNewRoomTarget`, `useNewRoomTarget.ts`, #990).
- `reportedStatus/`: a room's latest `status: <state> — <task>` mail (#913,
  `mail_last_status_by_room`). Display only: never a sign-off, never phase, dots, badges or order. Only the
  mail-capable lead harness carries it; any later turn in the room hides it.

### Room strip (#76)
`roomGroups.ts` (pure, table-tested), `RoomStrip.tsx`, `GroupRow.tsx`.
- Two rows: one tab per segment (plain room or group), and a second row only
  when the active room's segment is a group (`segmentOfRoom`). A lone room never
  gets one. No
  collapse state (a single row with collapse was rejected).
- Group key = (daemon, normalized `repoRoot`); the main checkout leads and is a
  dimmed placeholder when not open. A drop across daemons is refused
  (`roomDrop.ts`). A gated repo-mismatch room is never grouped
  (`buildStrip`'s `ungrouped`).
- A `GroupTab` has no close button; its name is the lead room's `name` when
  open (#241). Top-tab click / Alt+N returns to the group's last-used room
  (`lastUsedByGroup`, in memory only, `useRoomStripNav.ts`).

### Terminal
- `LiveTerminal.tsx` + `useTerminalSpawn.ts`: xterm.js to PTY. Mounting asks
  the daemon to ensure the harness; unmount only detaches, never kills (#731).
- The calls are `harness_ensure_running` and `harness_detach` (by attach id).
  Output is a per-attach channel, one viewer's sink (`PtyEvent`:
  `data` frames, `exit`). All active rooms and all their harnesses stay mounted,
  hidden with `display:none`, so terminals survive tab switches.
- The opencode port comes from the ensure result (`EnsureResult.opencodePort`,
  #754). Restart harness is the `RestartHarness` command, allowed on an exited
  harness (#768); Enter on an exited pane sends `StartShell`.
- PTYs outlive the app: quitting leaves them running unless the
  `stopDaemonOnQuit` pref (default off) is on (`quitDaemon.ts`).
- The mount key (`mountKeyFor`, `harnessMounts.ts`: id, `restartGen`, launch mode) is all
  that remounts; rewriting `cmd` does not (#759).
- The widget follows the daemon's `grid` events and only proposes sizes, with
  no repaint resize (#808, `terminalFrames*.ts`). `terminalFit.ts` fits one
  column narrower when rows would overrun the scrollbar (#527).
- `ptyInputQueue.ts`: keys typed while attaching replay once, in order (#950).
- Enter on an exited pane asks the room's own daemon for the shell on every
  press, never another daemon's as fallback (`postExitShell.ts`, #1027).
- File drop: `terminalDrop.ts` asks the `insert` gate. A room on another host
  refuses the drop (`remoteDropRefusal`; the paths name local files, #991).
- Path links (`terminalPathLinks.ts`, `pathClick.ts`) resolve on the room's
  daemon. In a remote room a click opens only in the room's Files/Design
  harness, else a notice, never the OS opener (#991; the test is
  `isRemoteDaemon`, `localDaemon.ts`). A click on this build's
  own `skein://` link is resolved in-app (`ownLinkOpen.ts`, #821).
- `emulatorGate/` is test-only: recorded PTY output replayed through a
  headless xterm and compared with the daemon's frames (#793).

### Harness metadata and events
- `harnessEvents*.ts`: the webview's own adapter channels, used only for
  non-phase effects (Claude CLI version, opencode session capture and agent,
  Hermes session capture). Phase hears the adapters in the daemon.
- `opencodeShellFollow.ts` / `opencodeShellClaim.ts` (#517): follow an opencode
  restarted from the post-exit shell. `--session <id>` re-binds
  `Harness.sessionId`; `--port <p>`, once that process is confirmed listening,
  re-points the SSE adapter. Without `--port` there is no event source: status
  is not live until Restart harness (#490), and the pane hints once. Claim only
  a process proven alive (or port confirmed), as `Harness.shellClaim`
  (`SetShellClaim`, #758), so a restart resumes `opencode --session <sid>` on a
  **new** port; the claimed port is never reused. Skein's teardown never
  releases the claim, only two empty scans in a row do (`ReleaseShellClaim`).
- `agents.ts` (#247): the agent is chosen before the process starts (second step
  of `+ harness`, and New room, remembered per folder; a folder's memory wins
  over the Settings default). The verdict on a stored name is the daemon's
  (`list_harness_agents` `check`, no TS validation). Re-checked at every view
  spawn (`terminalSpawnAgent.ts`; a degraded list never blocks): only a fresh `claude --agent X` fails
  loudly, resume and opencode fall back silently. A row without MCP in its
  tools cannot see the review tools and must be badged (#215).
- `harnessAgent.ts` (#248): Claude is "agent X"; opencode is "started as X" or
  "last message to Y". "Last message" comes from an SSE `message.updated` for a
  **user** message of the harness's **own** session (assistant messages report
  `compaction`; `/event` carries subagent child sessions). The observation is
  never written back to the record, which resume passes again.
- `harnessModel.ts` (#342): "<model> · last turn"; store is
  `useHarnessContextSizes.ts`.
- `subagents.ts` / `backgroundTasks.ts`: read-only views of the daemon's lists.
  `workingCount` excludes attach-time orphans (#277).
- `harnessInput.ts` (re-exports registry / gate / send, #238): the registry a
  `LiveTerminal` fills once its PTY is live, for `insertText` and the
  composer-draft state. `useDaemonDelivery.ts` reports client-only facts
  (`clientFacts.ts`); `mailHeldMirror.ts`, `useMailDisplay.ts` show held mail.

### Design pane and Files
- Design: `Design*.tsx`, `design*.ts`, `useDesign*.ts`.
- Files (#185): `FilesBody.tsx`, `FileTree.tsx`, `editor.ts` (CodeMirror 6),
  `useFileBuffers.ts`, `filesRegistry.ts`. `FileTree` lists with `list_dir`;
  `FilesBody` reads `read_file_text` and saves `write_file_text`, which
  round-trips an mtime token to detect a stale write.

### Opening from outside (#255)
`useOpenRequests` + `openRequest.ts`; when the slot is taken and how a path
resolves: `../src-tauri/CLAUDE.md`. Here: stay in the current room if it is one of
the equal owners; else focus or `unarchiveRoom`; else open New room seeded with
the enclosing checkout, always on the **local** daemon (#991,
`fromLocalFolder`). A `skein://room/` link (#812) jumps like a notification
click, with a notice when the room or harness is gone.

### Other
- `RightPane.tsx`: Live Context / Review tabs, both stay mounted
  (`display:none`), Mod+R toggles (#212). The seam movable panes would need.
- The status bar's plan segment only mirrors the daemon's report (#900,
  `docs/plan-usage.md`).
- `controlCenter/`, `todos/`, `spawnEnv/` (instant settings), `SpawnEnvPanel.tsx`
  (#197), `CliShimPanel.tsx` (#255), `ReopenRoomModal.tsx` (close = archive),
  `prefs.ts` (localStorage UI prefs).
- Folders with their own CLAUDE.md: `hosts/`, `newRoomHosts/`, `hostFolder/`,
  `settings/`, `structured/`, `liveContext/`, `review/`, `mdPreview/`,
  `pendingRooms/`.

## Flat files whose rules are in a subfolder CLAUDE.md

| Files here | Read |
| --- | --- |
| `Settings*.tsx`, `SpawnEnvPanel.tsx`, `ContextLimitsEditor.tsx` | `settings/CLAUDE.md` |
| the context and env-profile stores, `useHostRooms.ts` | `hosts/CLAUDE.md` |
| `NewRoom*.tsx`, `useNewRoom*` | `newRoomHosts/CLAUDE.md`, `pendingRooms/CLAUDE.md` |
| `MissingFolderCard.tsx`, `RepoMismatchCard.tsx` | `hostFolder/CLAUDE.md` |
| `HarnessPaneBody.tsx`, `useSetFrontEnd.ts` | `structured/CLAUDE.md` |
| `FilesBody.tsx`, `ImageView.tsx` | `mdPreview/CLAUDE.md` (Markdown and images) |
| `RightPane.tsx` | `review/CLAUDE.md`, `liveContext/CLAUDE.md` |
