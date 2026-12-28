# harness_phase

The authority on which phase each harness is in (spawning / running / idle / waiting /
permission / exited) (#732). The webview only mirrors it and runs no phase rules.

- `machine.rs` `PhaseMachine` is pure (no threads, I/O or clock; `now_ms` is passed in);
  `lifecycle.rs`, `io.rs`, `permission.rs`, `deferral.rs`, `work.rs` are `impl` blocks on it.
- `service.rs` `PhaseService` owns the one mutex, the clock and the `translate/` translators.
  The lock is never held across a callback or I/O.
- `driver.rs`: `skein-phase-deadline` sleeps until `next_deadline` (`deadline.rs`) and ticks
  then (there is no 1 s tick, #761); `skein-phase-supervisor` runs every 5 s. A new timed
  rule needs its instant in `deadline.rs`, or nothing wakes for it.

## Publishing

- `stream.rs`: a `PhaseUpdate` per changed harness on `skein://harness-phase`, `seq` = the
  per-daemon event seq, stamped under the service lock (`docs/skeind-event-sink.md`).
- The wire type is `PhaseView`, never `HarnessActivity`. It holds only what clients read; a
  test pins its keys, so adding a field is deliberate.
- The `skein-phase-out` thread writes the `harness_events` rows, then emits. No client
  writes those rows.
- `listener.rs` (#733): the one tap for `prompt_delivery/`. It runs under the lock, so it
  only hands the notice on and never calls back into the service.

## Inputs

- Adapter events arrive through `sinks.rs` `Tee`: the phase sink is sent first and its
  result dropped, so it can neither fail nor starve the client's stream.
- Client-only inputs (`client_input.rs`, six kinds): keystroke, induced-output mute, launch
  signal, session switch, startFailed, restartRequested. The daemon reads the screen itself
  and records its own prompt submits (the screen comes through `pty/observer`,
  `PtyObserver::wants_screen`).
- The mute (`INDUCED_MUTE_MS` 800) is kept per client connection (#983): muted while any
  client's window is live; `DaemonLink::client_closed` leads to `drop_client`, which ends a
  closed connection's windows.
- A keystroke from any client counts as user input.
- A translator that is not `live` drops events: a straggler from an old tail must not feed
  the new session (#116, #422).
- Subagent and background events never change the main session's phase directly (#298);
  the exceptions are `clear_permission` and `reclaim_delegation_from_adapter`.

## Authority and watchdogs

- While an adapter is `authoritative`, the L2a idle and L2b pattern rules stand down.
- `adapter_silent` (#259): 10 s after a submit with no adapter event, authority is dropped.
  A typed Enter that left no transcript file anywhere stands it down instead
  (`typed_silence.rs`, probe `resume::claude_transcript_anywhere`, #1080).
  Never armed while `spawning` (#644): that Enter answers a trust dialog.
- Launch-silent (#273): 15 s in `spawning` with no launch signal hands the harness to L2a. A
  late launch signal recovers only this case, never `adapter_silent`.
- `recover_unheard_silence` (#404): once per spawn, when a delivery-made degrade is rolled
  back.
- Screen rule (`screen.rs`, `screen_reader.rs`, #623/#809): Hermes never goes byte-quiet, so
  its phase comes from the rendered screen, 2 equal reads in a row. Every screen rule falls
  through to `Unknown` on doubt.
- Hermes fires no hook at launch: `launch_watch.rs` stands in, two `ready` readings while
  `spawning` count as the launch signal.

## Permission (#86)

`permission` is its own phase, not `waiting`, and outranks everything.

- Claude's transcript records nothing when a dialog opens. The signal is the plugin's
  `PermissionRequest` hook, POSTed to `/api/harness/permission` (does not fire for
  auto-approved tools). Injection off = no permission phase, just `waiting`.
- The route gates it (`agent_api/phase_tap.rs`): in post-exit-shell mode only a matching
  shell claim is accepted (`skein://harness-permission` is still emitted; the webview does
  not listen); a structured harness uses its ACP request instead
  (`structured_permission.rs`, #937). It logs one `info!` line per request (#176).
- Nothing says when a dialog is answered. A decisive keystroke clears it
  (`is_decisive_input`: arrow and focus escape sequences do not count), backed by the next
  tool result, prompt or end of turn. PTY output and "still working" events never do
  (`set_running_from_adapter` with `clears_permission: false`).
- A `permission` set by the ACP adapter (source `AcpPermission`) ends only by
  `structured_permission_closed` or the process exiting (`apply_phase` in `machine.rs`); the
  keystroke and transcript rules here are for the other sources.
  An end of turn that arrives while it is open changes no phase then; the release goes to
  `running` and replays it, so the harness reads `waiting` at once (`release_permission`),
  unless delegated work is still running: the deferral then decides, as for any end of turn.
- opencode has exact `permission.asked` / `replied` ids; its `question.*` events map to
  `waiting`. Child sessions are not filtered: their prompts block the user too.
- A subagent's answering tool result lands only in its own transcript, and a mouse click is
  not a keystroke, so the badge used to stick (#298). `SubagentToolResult` calls
  `clear_permission`, which only moves `permission` to `running`: never another phase, never
  a notification.
- Keep the `agent_id` correlation: clear only if the stored `permission_agent_id` is `None`
  or equals the reporting subagent's. Without it, subagent A's unrelated result clears B's
  open dialog and the harness reads `running` while blocked. `None` clears unconditionally
  (early is recoverable, stuck is the bug). A keystroke and adapter loss
  (`release_permission`) also clear whoever opened it, except an adapter-set
  (`AcpPermission`) permission, which neither ends.

## End-of-turn deferral (#277, #446)

A main session that ends its turn with delegated work running is not `waiting` ("your
turn"): measured on 127 real session dirs, 119 (94%) of 1,894 end-of-turns with a subagent
still running.

- `awaiting_prompt_from_adapter` arms a deferral and changes no phase (decision (c) on #277:
  no new phase). Route Claude's end of turn through it, not `set_waiting_from_adapter`.
- `outstanding_work` = working subagents + working background tasks. One deferral, one set
  of timers. Nothing here is Claude-specific; opencode registers no subagents today. Needs
  no config injection (only the permission signal does).
- Usual exit: any main-transcript work signal disarms it, and the session's own next end of
  turn flips to `waiting`.
- `DELEGATION_SETTLE_MS` 60 s: flushes once the working set stays empty
  (`delegation-settled`). Over 1009 real delegations the main session always woke after the
  subagent's terminal row: 27 ms median, 1.7 s p90, 54.1 s max.
- `DELEGATION_CEILING_MS` 15 min of total subagent silence presumes subagents gone and
  claims nothing finished (`delegation-ceiling`). Of 1038 real subagents 2.4% had a quiet
  gap over 10 min, so a false "gone" is possible but costs only an early notice; a leaked
  entry means permanent silence.
- A live start that arrives after the session already read `waiting` re-arms the deferral
  (`reclaim_delegation_from_adapter`, `delegation-resumed`, #634).
- Attach-time entries (`from_attach`) are listed but never counted: they are typically
  orphans of a dead process (2.8% of real subagent transcripts), and a missing `.output`
  trailer does not mean a task runs.
- Held mail and nudges go out on either release through the ordinary transition to
  `waiting`; while armed, a harness also counts as a safe point to send a prompt (#381).
- `session_switched`, adapter detach and exit disarm it; a session switch also forgets the
  registries, since the new tail never reports the old ends.
- `queueTranscriptOnly` rows are not work signals (#440): they once disarmed the deferral
  and left the ceiling unarmed.

### Background task ceilings

- A non-persistent `Monitor` with a timeout ends at start + timeout (`expire_due`, also run
  from the tick because the adapter only sweeps on transcript ticks).
- Bash/PowerShell and persistent or timeout-less Monitors get `BACKGROUND_TASK_CEILING_MS`
  15 min from the later of armed and started, then are marked `overdue`: still listed, no
  longer counted (so it cannot re-defer the next turn). The notice says "still running",
  never "finished".
- If a ceiling released anything (subagent or task) and nothing is left outstanding, the
  deferral flushes at once, with no settle window, to `waiting`, source `delegation-ceiling`
  (the app words the notice from the source). A Monitor that expired at its own timeout
  counts as ended, so the normal settle applies.
- Why 15 min: Bash-woken wake-ups had median 215 s, p90 about 20 min; 28% of affected
  end-of-turns were woken by the human first; some tasks never end. Tune from
  `harness_events` `delegation-ceiling` rows. Evidence: `docs/background-task-recon.md`.
- Work watchdog (`tick_stale_work`, #441, `work-watchdog`): `running`, authoritative, no
  deferral, work outstanding and no turn signal, subagent activity or new task for 15 min:
  presume it gone, go `waiting`. It catches an unrecognised row shape that disarmed a
  deferral. Safe only while Claude Code caps a foreground shell call at 10 min.

## Supervisor (#423)

- `invariants.rs` checks, `supervisor.rs` applies repairs. Anything that asks "is work
  outstanding" counts subagents plus background tasks (`background_working`).
- `mail_held` gets facts only from the caller (`prompt_delivery/`, published `MailFacts`).
