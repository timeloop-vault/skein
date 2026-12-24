# CLAUDE.md

Skein is a prototype IDE for driving AI coding agents, built around the
design in `docs/design/`. A **room** (top-level tab) is a task backed by
its own git worktree; each room owns N **harnesses**, all sharing the
room's worktree. Most harness kinds are AI coding CLIs in real PTYs
(Claude Code, opencode, a stub gh-copilot, a plain shell); `files` is
the exception — a **non-PTY** harness (#184) that browses and edits the
worktree. That is why `HARNESS_KINDS` carries a capability model
(`pty` / `resume` / `notify` / `agents`) instead of assuming a terminal.
"Session" in Skein vocabulary means only one thing: the harness tool's
own conversation id (`Harness.sessionId`), used to resume conversations
across restarts.

Skein is daily-driven on macOS and Windows via auto-updating v0.2.x
releases. The original 8-chapter build plan is complete.

**Where the work is.** GitHub issues are the only backlog; this file
does not restate their status. The order of attack is
`gh issue list --label priority-high`; parked ideas live in
`docs/backlog.md`; design decisions for the review surface are recorded
on epic #52. `docs/audit-2026-07-03.md` §5 is a historical snapshot,
not a roadmap. The "Skein roadmap" project board
(https://github.com/orgs/timeloop-vault/projects/4) shows the same
issues by track and status; its Priority field mirrors the label, which
stays the order of attack. Two standing decisions that no issue body
will tell you:

- **Skein performs no git mutations.** It does not commit, merge, push
  or open pull requests (D9 on #52, corrected 2026-09-09 after #229
  shipped and was reverted). The reviewer's sign-off is the one fact
  Skein owns; the agent lands branches by reading
  `.claude/skills/pr-workflow`. A tested git-CLI write layer survives
  unshipped in `2bcae5a` (tag `archive/214-land-actions`) — lift it, don't
  rewrite it, if an issue ever needs writes.
- **Reviews happen after the fact, against git.** The review unit is
  still committed work on the room's branch, so the branch and commit
  scopes stay git-only and nothing needs to cover gitignored paths —
  but the pending scope's baseline discovery runs off a per-room
  filesystem watcher (#221) and therefore does work in a non-git room,
  with no `git status` catch-up for changes made while Skein was
  closed, so it only ever discovers from live watcher ticks.

## Stack

- **Tauri v2** desktop shell (Rust, edition 2024); plugins: updater,
  dialog, clipboard-manager, opener, notifications (the notifications
  plugin is skipped in macOS debug builds — its Swift bridge needs a
  real .app bundle), single-instance + deep-link (#255 — registered
  first; a second launch forwards its path to the running Skein and
  exits)
- **React 18 + strict TypeScript** UI (Vite); xterm.js for terminals,
  react-virtuoso for the activity feed, CodeMirror 6 for the file
  editor (#185)
- **Thirteen Rust workspace crates** — `skein-git`, `skein-harness`,
  `skein-review`, `skein-procprio`, `skein-sysload`, `skein-webshot`,
  `skein-winnotify`, `skein-proto`, `skein-daemon`, `skein-pipe`,
  `skein-client`, `skeind`, `skein-tray` — plus
  `app/src-tauri`, which is deliberately **excluded** from the
  workspace. Every cargo command therefore needs running twice; see
  Conventions
- **Three processes since #800:** the Tauri app (`skein-app`, the
  webview and OS shell), the daemon `skeind` (rooms, PTYs, phase, the
  agent API) and the tray helper `skein-tray`. The app reaches skeind
  over a local socket (owner-only named pipe on Windows, Unix socket
  elsewhere); there is no embedded mode and no fallback. Since epic #585
  the app can also hold connections to remote skeind daemons
  (`DaemonSet`, one supervisor per daemon); see docs/remote-mode.md
- **axum** on skeind's tokio runtime, for the localhost
  agent API + MCP endpoint (#213) — the hyper/http/tower stack under it
  was already locked via reqwest
- **Biome** lint + format (frontend), **clippy pedantic** `-D warnings`
  (Rust)
- Pre-commit hook in `.githooks/pre-commit` (activate:
  `git config core.hooksPath .githooks`) runs, in order: an `npm ci` in
  `app/` when `node_modules` is missing or older than `package-lock.json`
  (#834, so a fresh worktree needs no manual install), a warn-only
  file-size check (#452), cargo fmt, clippy, and tests for BOTH the
  workspace and `app/src-tauri`
  (excluded from the workspace — `cargo test --workspace` does NOT
  reach its ~160 unit tests; #168), then tsc, vitest and biome. Note the
  workspace fmt needs `--all`: with two members, plain `cargo fmt`
  fails with "Failed to find targets" (#209).

## Layout

    skein/
    ├── crates/skein-harness/        # Tauri-free reader for the harnesses' own stores (#209):
    │   ├── src/{claude,opencode}.rs #   Claude JSONL paths/rows/usage/cost-state + subagent
    │                                #   discovery; opencode.db sessions/tree/assistant messages.
    │                                #   Since #276: the agent-<id>.meta.json sidecar parse
    │                                #   (undocumented upstream, every field optional) and the
    │                                #   terminal-stop_reason check that tells a subagent
    │                                #   transcript's own end of turn from its exit — it has no
    │                                #   user to await, so those are the same event. Shared with
    │                                #   the standalone cost tooling — parser fixes go HERE
    │   └── src/claude/inputs.rs     #   #1128: everything a user asked in a session, uncut (prompts, slash commands, queued
    │                                #   prompts, answers, tool results, compaction), unparsed lines counted
    │   └── src/agents/              #   Which agents each CLI accepts at `--agent` (#246).
    │                                #   Names come from the CLI itself — an unknown --agent makes
    │                                #   Claude enumerate its own list; opencode has `agent list`.
    │                                #   Disk parsing is enrichment ONLY (description + the tools
    │                                #   allowlist), because globbing the config dirs drifts silently
    │   └── src/pricing.rs           #   #258: model prices from the embedded pricing/pricing.toml
    │                                #   (normalize, resolve, short_name, usd_*; unknown model =
    │                                #   None). Shared with harness-cost in the agents repo, so
    │                                #   changes stay additive
    ├── crates/skein-git/            # Pure-Rust libgit2 wrapper. Tauri-free, sync, local-only
    │   └── src/lib.rs               # Re-exports only (#19 split): repo (open, branches,
    │       {repo,worktree,status,   #   head_branch), worktree (add/list/remove_worktree,
    │        diff,error,range}.rs    #   propose_worktree_path → sibling dir <repo>-wt/<slug>),
    │                                #   status (worktree status), diff (diff_workdir, head_blob
    │                                #   — the review baseline's source, #211), error (the one
    │                                #   GitError/Result), range (commit-range queries, #212).
    │                                #   Every public symbol still imports from the crate root.
    │                                #   READS ONLY, deliberately: Skein performs no git
    │                                #   mutations (D9 corrected, #182 closed not planned).
    │                                #   A tested git-CLI write layer sits unshipped in
    │                                #   2bcae5a (tag archive/214-land-actions) — lift it, don't
    │                                #   rewrite it, if an issue ever needs writes
    ├── crates/skein-proto/          # Wire types skeind and its clients share (#580, epic #575).
    │   └── src/lib.rs               #   Pure data, serde only: the Room/Harness family (rooms),
    │                                #   RoomChange/RoomsChanged (room_mutations; RoomMutation itself is gone, #970,
    │                                #   #729), RoomCommand/RoomsExecuteOutcome (room_commands,
    │                                #   #756), HarnessEvent/HarnessAction (harness_log), HarnessKind,
    │                                #   PendingDto/TranscriptStatDto (resume), DropReason
    │                                #   (spawn_env), events.rs (#757: Sequenced/LoggedEvent/Replay, the
    │                                #   event seq envelope), request/ (#794: Request, one enum per
    │                                #   command group, Reply, Response) and PROTO_VERSION.
    │                                #   #795 added wire/ (pure, no tokio): the 9-byte frame
    │                                #   header and FrameKind, Hello/HelloReply with the
    │                                #   two-step version parse, the response envelope
    │                                #   (encode_response/decode_response, not Reply's serde
    │                                #   form) and Endpoint. Golden tests pin the wire form;
    │                                #   changing it bumps PROTO_VERSION (2 since #796, 3 since #798, 4 since #797, 5 since #800:
    │                                #   the read-only `rooms` request `list`, every stored room,
    │                                #   6 in #898, 7 since #900: the `plan_usage` request,
    │                                #   8 since #937: `structured` requests, `Harness.front_end`,
    │                                #   9 since #938: `structured` attach/detach, the Structured stream kind,
    │                                #   10 since #758: eight room commands, StartShell, SetShellClaim,
    │                                #   ReleaseShellClaim, DeleteRoom, SetRoomRetired, RepointRoom,
    │                                #   RenameHarness, SetActiveHarness,
    │                                #   11 since #947: `structured` setConfigOption, the config_option_update update,
    │                                #   12 since #842: `Harness.lastSize` (`TermSize`), `Room.gate` (`RoomGate`),
    │                                #   the `rooms` requests recheckGate and confirmSameRepo, and
    │                                #   harness_started.rs (`HarnessStarted`, the `skein://harness-started` event);
    │                                #   #970 removed in the same bump the `rooms` request `apply`
    │                                #   and the ensure request's `run_shell`),
    │                                #   13 since #976/#981: `HelloReply::Ok.daemonId`/`hostName` (persistent id in `<data_dir>/daemon-id`), and the `workspaces` group (list, browse),
    │                                #   14 since #977: the `devices` group (openPairing, list, revoke); devices.rs holds its replies (`PairingOpened`,
    │                                #   `DeviceList`) and `format_pairing_string` / `parse_pairing_string` (`skeinpair1.<code>.<key hash>`);
    │                                #   #979 added `PairRequest` / `PairResponse` there, the HTTP bodies of `POST /pair` (no PROTO_VERSION change),
    │                                #   #980 added `Endpoint::Remote(RemoteEndpoint {addr, key_hash, token})` in wire/endpoint.rs (token redacted in Debug; never
    │                                #   serialized, no PROTO_VERSION change),
    │                                #   15 since #991: the `fs` requests `resolvePaths` (`{cwd, candidates}`) and `pathInRoom` (`{root, path}`),
    │                                #   16 since #992: the `design` request `fetch` (`{roomId, path, query, offset}`); design_fetch.rs holds its reply codec (meta + 1 MiB chunk),
    │                                #   17 since #344: the `telemetry` group (`rollup`); telemetry.rs holds its scope, window,
    │                                #   grouping and the `TelemetryRollup` reply,
    │                                #   #1107 joined 17 (daemon-to-daemon link, wire types only): peer.rs, peers.rs,
    │                                #   request/peers.rs, `ClientKind::Daemon`, `Capability::Peer`, `Hello.daemonId`,
    │                                #   `HelloReply::Refused.code`, `ClientCall::Peer`, `daemonId` on createdBy/closedBy records
    │                                #   #1120 joined 17 without a bump (no release carried it): the `structured`
    │                                #   requests folderTrust / folderTrustAccept and folder_trust.rs (`FolderTrustReport`),
    │                                #   #900 added plan_usage.rs (PlanUsage, PlanUsageWindow)
    │                                #   #937 added `FrontEnd` on the Harness record (rooms.rs),
    │                                #   the `SetHarnessFrontEnd` room command, structured.rs
    │                                #   (PendingDialog, PermissionAnswer) and request/structured.rs
    │                                #   #938/#939 added harness_update/ (`HarnessUpdate`, tagged
    │                                #   `sessionUpdate`, ACP's variant names plus Skein's own
    │                                #   turn_ended/permission_request/permission_resolved and
    │                                #   `unknown {tag, raw}`) and `StructuredStreamItem` (structured.rs:
    │                                #   attached/started/update/ended/live, `seq` per harness)
    │                                #   #796 added wire/stream.rs (StreamKind,
    │                                #   `Request::stream_kind`, Subscribe, StreamItem and
    │                                #   the stream codecs), the kinds RequestNow 0x20,
    │                                #   StreamJson/StreamBytes/StreamEnd/StreamClose
    │                                #   0x21-0x24, Subscribe 0x30 and Event 0x31, and
    │                                #   streams.rs (PtyEvent, ClaudeEvent, OpencodeEvent,
    │                                #   BackgroundKind, OutcomeStatus, moved here from the
    │                                #   daemon and skein-harness)
    │                                #   #798 added lifecycle.rs (DaemonStatus, RunningHarness)
    │                                #   and the request group `daemon` (status, stop);
    │                                #   (PROTO_VERSION 3)
    │                                #   #797 added wire/client_call.rs (ClientCall, the kinds
    │                                #   ClientCall 0x40 and ClientReplyJson/Bytes 0x41/0x42,
    │                                #   which bump PROTO_VERSION to 4; png_size)
    ├── crates/skein-daemon/         # The Tauri-free server side (#580): `cargo tree -p
    │   └── src/                     #   skein-daemon` lists no tauri. Depends on skein-proto,
    │                                #   skein-harness, skein-git. Holds db/ (the sqlite layer),
    │                                #   spawn_env (+ login_env), spawn_settings (+ env_profile,
    │                                #   priority), tool_groups, watcher, ignore_filter,
    │                                #   worktree_key, room_paths, resume (the probe logic), and
    │                                #   the seams event_sink, stream_sink, paths. #581 part 1
    │                                #   added fs, git, rooms (load_rooms logic), perf_hist,
    │                                #   perf_spans (SpanAgg/SpanSnapshot), design/ (serve,
    │                                #   rewrite, device, change_filter, entries + the .js
    │                                #   shims), review + review/discovery, and review_surface
    │                                #   (all but its Tauri commands). app/src-tauri
    │                                #   re-exports each at its OLD path (`pub(crate) use
    │                                #   skein_daemon::db;` in lib.rs), so importers are
    │                                #   unchanged. `test-support` feature = db::test_support
    │                                #   for the app's tests. #581 part 2 added the engines:
    │                                #   pty/ (PtyManager, procscan, priority, opencode),
    │                                #   harness_config, agents, harness_action_event,
    │                                #   harness_actions_{claude,opencode,hermes},
    │                                #   harness_events_{claude,opencode}, harness_work_hermes,
    │                                #   hermes_profile/, opencode_sidecar/, plus the small
    │                                #   agent_endpoint, tls, build_info (version set once by
    │                                #   the app), harness_log and spawn_env/{state,lookups}.
    │                                #   New deps: portable-pty, sysinfo, listeners, reqwest,
    │                                #   rustls, futures-util, skein-procprio, skein-review.
    │                                #   #582 added agent_api/ (the axum server, verbs, MCP,
    │                                #   all its tests) plus agent_api/client.rs, the seams
    │                                #   for what it asked the Tauri app for (ClientRequests,
    │                                #   WebviewCapture; spawn settings are a shared
    │                                #   Arc<SpawnEnvState>), and daemon.rs (`Daemon::build`
    │                                #   constructs every piece and returns the two server
    │                                #   futures) and transport.rs (`InProcessTransport`:
    │                                #   events + client requests + capture; since #794 also
    │                                #   the `DaemonLink` trait and `InProcessLink`; since #800
    │                                #   only skeind uses them, internally, behind the socket
    │                                #   server — the app no longer does). No `tauri`
    │                                #   anywhere in it. #734 made create_room, close_room,
    │                                #   open_harness and close_harness run in the daemon
    │                                #   (verbs/{room_create/,room_close,harness_control,
    │                                #   harness_build,close_apply,room_naming}.rs; no webview
    │                                #   round trip), added agent_api/token_lifecycle.rs (a
    │                                #   RoomStore observer revoking a room's token on
    │                                #   archive or removal) and daemon_handles.rs (store,
    │                                #   runner, harness config). #729 added room_store/ (the
    │                                #   in-memory authoritative RoomStore: structural,
    │                                #   persist, shared (the helpers `execute` uses, incl.
    │                                #   `clear_daemon_owned`), edit_room (field-level room
    │                                #   edits); `apply` went in #970; #755 added edit, the field-level path; #756
    │                                #   added commands, the intent path behind
    │                                #   `RoomStore::execute`, and the per-room revision) and
    │                                #   db/room_rows (per-row writes).
    │                                #   #730 added harness_argv/ (cmd_for_kind, resume,
    │                                #   remote, agent_check, opencode_v2, plan: the argv
    │                                #   builders ported from the frontend; since #754 they
    │                                #   pick no opencode port) and spawn_env/default_agents.
    │                                #   #731 added harness_runner/ (HarnessRunner:
    │                                #   ensure_running spawns from the stored record and
    │                                #   attaches the adapters, stop_harness, detach_view,
    │                                #   reconcile on RoomStore::observe; #759 desired.rs: RunSpec,
    │                                #   the applied map, a two-way reconcile whose starts run on
    │                                #   the `skein-runner-reconcile` worker, and
    │                                #   `Daemon::start_rooms` (a rooms load at skeind start (#800),
    │                                #   then the worker starts open rooms' wanted harnesses),
    │                                #   rooms_load.rs (`RoomsLoader`: the load, then a poke of
    │                                #   the worker after every successful one, zero rooms too;
    │                                #   #785 replaced boot_resume, the boot preparation pass,
    │                                #   with room_store/normalize.rs: `normalize_loaded` runs
    │                                #   on the first fill only, under the store lock, and
    │                                #   returns shell-mode harnesses to their tool, clears stray
    │                                #   shell claims, strips legacy opencode args)
    │                                #   and pty/sink_slot (the replaceable raw output sink;
    │                                #   #850: on Windows it answered ConPTY's first cursor query;
    │                                #   deleted in #810)
    │                                #   #752 added harness_argv/spawn.rs (`spawn_argv`) and
    │                                #   launch.rs (`migrate_launch`, removed by #785): `ensure_running` derives
    │                                #   the argv at spawn from kind, session id, a spawn-time
    │                                #   session-exists probe, agent and `Harness.launch`
    │                                #   #732 added harness_phase/ (the pure PhaseMachine,
    │                                #   translate/ for the Claude/opencode/Hermes events,
    │                                #   PhaseService the lock + clock, driven (#761) by
    │                                #   driver.rs: `skein-phase-deadline` sleeps until
    │                                #   deadline.rs's `next_deadline` (no 1 s tick) and
    │                                #   `skein-phase-supervisor` runs the supervisor every
    │                                #   5 s, stream.rs
    │                                #   = PhaseUpdate + the skein-phase-out thread that
    │                                #   writes harness_events and emits skein://harness-phase,
    │                                #   transcript_sampler for the supervisor, tests/ folders)
    │                                #   and pty/observer (the tap on a PTY's output and exit).
    │                                #   #1080 added harness_phase/typed_silence.rs (a typed Enter that left
    │                                #   no transcript file stands the silent-adapter watchdog down instead
    │                                #   of degrading the harness; the probe is
    │                                #   `resume::claude_transcript_anywhere`).
    │                                #   #794 added dispatch/ (`Dispatcher::from_daemon`, one
    │                                #   module per command group, one exhaustive match, and
    │                                #   `ClientStream`, the typed sink a streaming command
    │                                #   passes beside its request) and, in transport.rs, the
    │                                #   `DaemonLink` trait (`request`, `request_now` (in-process,
    │                                #   non-yielding; #920: refused before dispatch, by each group's
    │                                #   `yields` table, so a refused request runs nothing) and,
    │                                #   since #907, `request_ordered` (queues a
    │                                #   RequestNow frame in call order without blocking; the app's
    │                                #   pty_write/resize/redraw use it, and no Tauri command blocks
    │                                #   the main thread on the daemon) with `InProcessLink`
    │                                #   #795 made transport.rs transport/ (mod.rs is the old
    │                                #   file) and added SocketServer (claim, attach, serve; bind = both), the
    │                                #   listeners (listener_win/listener_unix), connection.rs
    │                                #   (hello, then requests handed over in arrival order, one writer, 256 in flight) and
    │                                #   frame_io.rs
    │                                #   #796 added transport/outgoing.rs (one queue and
    │                                #   writer per connection; stream items and events
    │                                #   never block, past MAX_STREAM_BACKLOG the
    │                                #   connection is closed), streams.rs (the channel
    │                                #   table and the socket StreamSink) and events.rs
    │                                #   (the subscription); event_seq.rs got
    │                                #   subscribers (`EventSubscriber`, `subscribe_live`,
    │                                #   `unsubscribe`)
    │                                #   #733 added prompt_delivery/ (the ONE deliverer: the
    │                                #   `skein-delivery` worker owns DeliveryCore; gate.rs is
    │                                #   the send gate, a port of canSendPrompt, with
    │                                #   `can_insert` for the file drop and a read-only check
    │                                #   (`harness_gate_check`, #733 part B); mail nudge,
    │                                #   review nudge, context-limit nudge (#689:
    │                                #   context_nudge.rs + context_flow.rs), prompt-library
    │                                #   items and deliver-now all write through it and PtyManager::write; daemon_env.rs
    │                                #   is the real DeliveryEnv; supervisor_facts.rs gives
    │                                #   the supervisor's `mail_held` its facts from the
    │                                #   worker's published `MailFacts`). Fed by hooks: the phase
    │                                #   listener, AgentApiState::set_mail_hook,
    │                                #   HarnessRunner::set_output_tap (daemon.rs start_delivery)
    │                                #   It IS the phase authority: the webview only mirrors
    │                                #   it and sends the inputs only a client can see
    │                                #   (client_input.rs; harness_runner/client_input.rs is
    │                                #   the validated entry point for them: startFailed and
    │                                #   restartRequested are dropped unless the harness is
    │                                #   stored, and run under the stored room id).
    │                                #   harness_work_hermes/attacher.rs
    │                                #   attaches the Hermes work poller in the daemon
    │                                #   #793 added pty/engine/ (the `TerminalEngine` trait, the
    │                                #   alacritty_terminal implementation behind catch_unwind,
    │                                #   the recorded fixtures and the replay test; since #760 the
    │                                #   frame hub calls it) and the
    │                                #   alacritty_terminal dependency
    │                                #   #807 added pty/redraw/ (the redraw encoder: grid to
    │                                #   VT-subset frames, per-viewer `ViewerState`)
    │                                #   #760 added pty/frames/ (FrameHub: one engine, N
    │                                #   viewers, one size owner; the frame scheduler) and
    │                                #   pty/output_path.rs (`PtyOutput`, a thin wrapper over the hub)
    │                                #   #809 made the daemon read its own
    │                                #   screen: harness_phase/screen_reader.rs (the Hermes reader,
    │                                #   once a port of screenPhase.ts), `PtyObserver::wants_screen` /
    │                                #   `screen` / `exit_notice`, the engine's bracketed-paste flag
    │                                #   in `gate_facts` (`PtyPort::bracketed_paste`), and
    │                                #   harness_runner/notices.rs (the exit banner, sidecar line)
    │                                #   #810 made frames the ONLY terminal path (docs/
    │                                #   skeind-terminal-design.md, "T-6 as built"): deleted the
    │                                #   raw path, the `SKEIN_TERMINAL` flag and `TerminalMode`,
    │                                #   pty/sink_slot, `run_coalescer`, prompt_delivery/paste_mode
    │                                #   (no PTY reads as no bracketed paste, so the gate refuses)
    │                                #   and the client screenReading / hermesLaunchPoll inputs.
    │                                #   #886: FrameHub::attach replaces the same connection's
    │                                #   earlier viewer of that PTY (pty/frames/state.rs
    │                                #   replace_older_views), keyed by StreamSink::client_view
    │                                #   (ClientView: connection + stream open order, stamped
    │                                #   in transport/streams.rs)
    │                                #   #902: viewer attach ids are daemon-wide (pty/frames/
    │                                #   attach_id.rs, seeded from the clock), so a late detach
    │                                #   from a replaced PTY matches no viewer of the new one
    │                                #   Added harness_phase/launch_watch.rs (the Hermes launch
    │                                #   stand-in: `PhaseMachine::tick` samples the stored reading
    │                                #   once per `TICK_INTERVAL_MS`, two `waiting` in a row fire
    │                                #   `L2c3HermesReady`, forecast by `next_deadline`; no client
    │                                #   needed) and pty/attach.rs (`AttachOutcome`, `ExitRecord`)
    │                                #   #757 added event_seq.rs (SeqEventSink wraps the transport's
    │                                #   EventSink once in `Daemon::build`: one per-daemon seq written
    │                                #   into every payload as a top-level `seq`, a bounded in-memory
    │                                #   replay log, `subscribe(instance, since)` answering events or
    │                                #   gap; socket clients subscribe live since #796). See
    │                                #   docs/skeind-event-sink.md
    │                                #   #798 added instance_lock.rs (the OS lock on
    │                                #   `<data_dir>/skeind.lock`, taken before sqlite opens;
    │                                #   only skeind takes it, since #800), lifecycle.rs
    │                                #   (Lifecycle, StopListener, `Daemon::status`/`shutdown`),
    │                                #   dispatch/daemon.rs (status, stop), harness_runner/
    │                                #   shutdown.rs (begin_shutdown, stop_all: no record
    │                                #   changes) and transport/shutdown.rs (+ `serve_until`)
    │                                #   #797 added client_router/ (ClientRouter: the in-process
    │                                #   client counts as every capability while attached, socket
    │                                #   peers by their hello capabilities; design.* first success,
    │                                #   files.dirty every capable client must answer, capture one
    │                                #   at a time), agent_api/client_ask.rs (the asks through it)
    │                                #   and transport/client_calls.rs (ClientCall out, reply in)
    │                                #   #900 added plan_usage.rs (PlanUsageState: the latest
    │                                #   status line rate-limit report) and
    │                                #   harness_config/statusline.rs (the `--settings` status line)
    │                                #   #937 added structured mode (experimental, claude only):
    │                                #   acp/ (the ACP client: JSON-RPC lines over any Read/Write,
    │                                #   no process, no harness), structured/ (adapter.rs: locate +
    │                                #   exact version pin; process, session, events, permissions),
    │                                #   harness_runner/structured*.rs (start/stop beside the PTY
    │                                #   `entries`, `Refusal::Structured`), harness_phase/
    │                                #   structured_permission.rs (the one permission signal),
    │                                #   dispatch/structured.rs (the `structured` requests),
    │                                #   prompt_delivery/structured_port.rs (`session/prompt`),
    │                                #   pty/sidecar.rs `structured_claude_env`, and the ignored
    │                                #   transcript probe (harness_events_claude/
    │                                #   transcript_probe_tests.rs, env SKEIN_TRANSCRIPT_PROBE).
    │                                #   #1094 added structured/trust.rs (`folder_trust`: reads Claude
    │                                #   Code's trust record; an untrusted or unreadable folder refuses
    │                                #   the structured start). #1087: a permission request no live
    │                                #   session can take is answered `cancelled`; a failed start ends
    │                                #   the session at the permission sink
    │                                #   #1120 added structured/brings/ (read-only inspection of what a folder
    │                                #   would bring), harness_runner/structured_trust.rs (report and accept),
    │                                #   db/folder_trust.rs (Skein's own trust record, out of the snapshots),
    │                                #   `Claim::HarnessFolder` in remote_scope/ and `TRUST_ALIASES` in
    │                                #   agent_api/mcp.rs
    │                                #   #938 added structured/translate.rs (ACP update ->
    │                                #   HarnessUpdate; the only place that knows `_meta.claudeCode`),
    │                                #   structured/stream.rs (`StructuredStream`: per-harness 4 MiB
    │                                #   replay log, seq, subscribers) and harness_runner/
    │                                #   structured_hooks.rs (the session's events into it)
    │                                #   #842 added room_gate/ (`evaluate_room`: the daemon's verdict
    │                                #   on a room's folder, disk and git only; `apply_verdict(s)`,
    │                                #   `folder_state`, actions.rs `recheck_gate` /
    │                                #   `confirm_same_repo`), room_store/edit_room.rs (field-level
    │                                #   room edits, origin `daemon-gate`), harness_runner/
    │                                #   view_size.rs (the last terminal size, flushed by the
    │                                #   reconcile worker), started.rs (the harness-started event)
    │                                #   and refusal.rs (`note_gate_refusal`, PTY and structured)
    │                                #   See docs/structured-mode.md
    │                                #   #976 added daemon_id.rs (`DaemonIdentity`: the persistent id in
    │                                #   `<data_dir>/daemon-id`, garbage fails startup; hello reply and status)
    │                                #   #981 added workspaces/ (`Workspaces`: the optional root, canonical; `list` = main
    │                                #   checkouts (`.git` a dir, 3 levels, cap 500), `browse` = sub-dirs, bare refusal codes) and
    │                                #   dispatch/workspaces.rs; skeind takes `--workspace-root` / `SKEIND_WORKSPACE_ROOT`
    │                                #   #977 added devices/ (`Devices`: device tokens, only their SHA-256 stored; the one open pairing, a
    │                                #   5-minute single-use code, hash in memory), db/devices.rs (the `devices` table, left out of the db
    │                                #   snapshots), tls_identity/ (`TlsIdentity`: key + self-signed cert in `<data_dir>/tls/`, SPKI hash),
    │                                #   dispatch/context.rs (`ConnectionOrigin` Local|Remote, `RequestContext`, `Dispatcher::dispatch_with`;
    │                                #   `Remote` only from the network listener) and dispatch/devices.rs (openPairing refused `local_only` off the
    │                                #   local socket, `not_listening` without `Daemon::with_listen`). Deps ring, subtle, rcgen, rustls-webpki, rustls-pki-types
    │                                #   #978 added transport/net/ (TLS + WebSocket listener: bearer check at the `/ws` upgrade, 401 uniform;
    │                                #   a duplex-pipe pump feeds `serve_connection` with origin Remote; `NetLimits` pre-auth bounds) and
    │                                #   `DaemonLink::request_with` (fail closed `remote_unsupported`); deps hyper, hyper-util, tokio-rustls,
    │                                #   axum `ws`. See docs/skeind-p3-design.md, "Slice 3 as built (#978)"
    │                                #   #979 added devices/connections.rs (live connections per device; revoke and the 5 s expiry sweep close
    │                                #   them, `devices.list` counts them) and transport/net/{pair,rate_limit,refusal}.rs (`POST /pair`, the
    │                                #   per-address failure limiter shared with `/ws`, the 401/429 answers, a per-device connection cap, a per-address share of the unauthenticated slots).
    │                                #   See docs/skeind-p3-design.md, "Slice 4 as built (#979)"
    │                                #   #980: transport/net/tests/{client,client_pair}.rs are the skein-client-to-daemon loopback wss tests (connect, pair;
    │                                #   they live here because this crate depends on skein-client, which must not depend on it). See "Slice 5 as built (#980)"
    │                                #   #982 added dispatch/remote_scope/ (`RemoteScope`: the workspace root and the stored room folders;
    │                                #   claims.rs = the exhaustive request-to-paths-and-ids table (`invalid_id` for ids that become file names; review paths go
    │                                #   through the handlers' own `relative_key`/`abs_path`; a room folder that is a filesystem root is skipped), gate.rs = the check) called once in
    │                                #   `dispatch_with` for `Remote` origins only, before any handler; a path that does not exist yet
    │                                #   resolves through its deepest existing ancestor. workspaces/scope.rs = the canonicalize step it
    │                                #   shares with `browse`. A remote `daemon.stop` is refused `local_only`. See docs/skeind-p3-design.md,
    │                                #   "Slice 7 as built (#982)"
    │                                #   #1022: `defaultCwd` answers a `Remote` origin with the workspace root (else
    │                                #   `no_workspace_root`); `Local` still gets the home directory
    │                                #   #991 added fs/terminal_paths.rs (`resolve_paths_impl`: terminal path candidates resolved on the
    │                                #   host: a lexical check against the room folders first (no disk, so no stat of a UNC or device path), then canonicalize and the canonical check; `null` outside every room folder, for a filesystem-root room (skipped) and past 64; `path_in_room_impl`, the old app-side
    │                                #   `files_path_in_room`) behind `fs.resolvePaths` / `fs.pathInRoom`; in remote_scope/claims.rs
    │                                #   resolvePaths claims only `cwd` (the handler nulls a candidate outside scope), pathInRoom claims `root` and `path`.
    │                                #   See "Slice 16 as built (#991)"
    │                                #   #992 added dispatch/design_fetch.rs (`design.fetch`: one page of one preview file, a paged `Reply::Bytes`, not a stream) over
    │                                #   `design::serve_path` / `Served`, the loopback route's own serving logic; a refused path (`..`) is a 404 reply, not an error. In
    │                                #   remote_scope/claims.rs `Fetch`, `ListEntries` and `WatchStart` claim `Claim::RoomFolder` (the stored room's folder must be in the remote scope; `path` goes through `resolve_under`); `PreviewBase` claims nothing.
    │                                #   No capability turned on: a remote daemon is still served no client calls. Net test: transport/net/tests/client_design.rs.
    │                                #   See "Slice 17 as built (#992)"
    │                                #   #343 added usage_rebuild/ (`UsageRebuild`: one background pass, 60 s after skeind's rooms load, that
    │                                #   replays the Claude transcripts into missing `api_usage` rows; pass.rs = the owner of each response,
    │                                #   transcript.rs = the crate fold, status.rs = the per-harness outcome) and db/usage_rebuild.rs (the marker,
    │                                #   `usage_rebuild_harness`, and `UsageReader`, a read-only side connection)
    │                                #   #1116 added harness_events_claude/usage_close.rs (`skein-usage-close`, every 60 s: writes the last response of a
    │                                #   quiet transcript, attached or from a stored to-do) and db/usage_close.rs (`usage_close_pending`); #1117 added
    │                                #   usage_rebuild/opencode_costs.rs (once: dates old v1 cost rows, fills source, model, session; own marker) and
    │                                #   harness_actions_opencode/step_key.rs
    │                                #   #344 added db/telemetry/ (`UsageReader::telemetry_rollup`: rows.rs = scope, row
    │                                #   families and identity, aggregate.rs = dedupe, window and sums, price.rs, window.rs,
    │                                #   upstream.rs = the `cost_state` check and incomplete harnesses) and
    │                                #   dispatch/telemetry.rs (`telemetry.rollup`, scope resolved against the room store)
    │                                #   #1108, the accepting side of a daemon link: db/peer_credentials.rs (hash only, left out of the snapshots),
    │                                #   devices/peer_{credentials,connections}.rs (one live connection per credential, replaced only when a newer hello is accepted; device revoke and expiry cascade),
    │                                #   dispatch/peer_scope/ (a peer sends the `peer` group only), dispatch/peers.rs (mint, list, setRooms, revoke;
    │                                #   all of `peer` still `not_implemented`), transport/hello.rs, transport/net/admitted.rs,
    │                                #   client_router's daemon id (`add_daemon_peer`, `daemon_peer`).
    │                                #   See docs/skeind-p3b-design.md, "Slice 2 as built (#1108)"
    │                                #   #1109 added peer_link/ (the dialing side: an owner-only file and one dial task per link), owner_only_file.rs and log_filter.rs.
    │                                #   See docs/skeind-p3b-design.md, "Slice 3 as built (#1109)"
    │                                #   See docs/skeind-crates.md
    ├── crates/skein-review/         # The review model (#211 D3/D4, #212 D6). Tauri-free, pure.
    │   └── src/{content,hunks,      #   content+hunks: classify what is on disk
    │             anchor}.rs         #   (text/binary/toolarge/symlink/unreadable), diff
    │                                #   baseline→worktree into hunks, and the two asymmetric
    │                                #   splices — accept (baseline moves, disk untouched) and
    │                                #   reject (disk moves, baseline untouched). Byte-exact:
    │                                #   both splice line slices that keep their terminators.
    │                                #   anchor: comment re-anchoring — anchor on the TEXT, not
    │                                #   the line number; three tiers (exact/exact-elsewhere/
    │                                #   max-overlap) then outdated. Never silently moves or
    │                                #   drops a comment; 22 table tests, no repo needed
    ├── crates/skein-sysload/        # System CPU % plus the system drive's disk busy % and
    │                                #   queue length (#639), sampled through Windows PDH
    │                                #   (`PdhAddEnglishCounterW`, locale-independent) at 1 Hz on
    │                                #   a background thread. Feeds the perf summary line's
    │                                #   ` | sys …` segment and the perf stall WARNs. Yields None
    │                                #   on other OSes, with no thread. Allowed `unsafe` on the
    │                                #   same terms as skein-winnotify, below
    ├── crates/skein-webshot/        # Native PNG of a rectangle of a Tauri webview (#552):
    │                                #   WebView2 DevTools `Page.captureScreenshot` with a `clip`
    │                                #   on Windows, `WKWebView takeSnapshotWithConfiguration:` on
    │                                #   macOS; a stub `capture` that errors elsewhere. It exists
    │                                #   because the design pane's preview is a cross-origin
    │                                #   iframe whose pixels script can't read. Renders even when
    │                                #   the window is covered or minimized, but a CSS-hidden
    │                                #   element yields a blank image. Called only by the app's
    │                                #   tauri_client.rs (`TauriWebviewCapture`), behind the
    │                                #   daemon's `get_design_screenshot` (skein-daemon
    │                                #   agent_api/verbs/
    │                                #   design_screenshot.rs). Allowed `unsafe` on the same
    │                                #   terms as skein-winnotify, below
    ├── crates/skein-winnotify/      # Windows-only OS toasts + COM click activation (#155):
    │                                #   unpackaged-app AUMID registration, a
    │                                #   INotificationActivationCallback so Action Center/cold-start
    │                                #   clicks work, foreground-window recovery, and
    │                                #   `is_foreground_window` (the app's first focus read,
    │                                #   because tao's `is_focused` reads false at a focused
    │                                #   startup on Windows, #1091). With
    │                                #   skein-webshot, skein-sysload and skein-procprio, one of
    │                                #   the workspace's FIVE crates allowed `unsafe` (with
    │                                #   skein-pipe): each has its
    │                                #   own `[lints]` table (not
    │                                #   `workspace = true`) setting `unsafe_code = "allow"` and
    │                                #   clippy `undocumented_unsafe_blocks = "deny"`, so every
    │                                #   unsafe block carries a `// SAFETY:` comment — raw
    │                                #   WinRT/Win32/COM (webshot: Objective-C) calls can't be made
    │                                #   safe otherwise. app/src-tauri keeps `forbid` and only
    │                                #   calls their safe functions
    ├── crates/skein-procprio/       # Lowers a spawned harness PTY child to BELOW_NORMAL
    │                                #   (Windows, OpenProcess + SetPriorityClass by pid) or nice
    │                                #   10 (unix, rustix, which is safe). Never raises priority.
    │                                #   It exists because cargo/rustc builds run by harnesses
    │                                #   inherit the class and otherwise starve Skein's WebView2.
    │                                #   Allowed `unsafe` on the same terms as skein-winnotify,
    │                                #   above; the unsafe is Windows-only. Also ends a spawned
    │                                #   harness PTY child's whole process tree (#190): a Windows
    │                                #   job object with kill-on-close, a Unix process-group signal
    ├── crates/skein-pipe/           # Owner-only Windows named pipe (#795): the user's SID, a
    │                                #   protected one-ACE DACL with the owner set explicitly,
    │                                #   remote clients rejected, first-instance flag, and the
    │                                #   DACL/owner read-back the client checks. Empty on other
    │                                #   OSes. The fifth crate allowed `unsafe`, same terms as
    │                                #   skein-winnotify, above. Since #977 also
    │                                #   `create_owner_only_file` / `file_is_owner_only` (Windows; the pipe's descriptor, for the TLS key file)
    ├── crates/skein-client/         # The connecting side of skeind's socket (#795): Client::
    │                                #   connect (hello, owner check on Windows), request()
    │                                #   multiplexed by channel id, every pending request fails
    │                                #   with "daemon connection closed" when the link drops.
    │                                #   Depends on skein-proto, tokio and (Windows) skein-pipe;
    │                                #   MUST NOT depend on skein-daemon, so a tray helper or CLI
    │                                #   can reuse it. Since #796: request_stream (a
    │                                #   StreamReceiver of raw StreamItems), request_ordered
    │                                #   and request_now_blocking (RequestNow), subscribe
    │                                #   (an EventReceiver) and closed(). Since #797: take_calls
    │                                #   (calls.rs), a CallReceiver of IncomingCalls, each
    │                                #   answered once with `reply` (a dropped one answers an error)
    │                                #   Since #980 `Client::connect` also takes `Endpoint::Remote`: TCP, TLS pinned to one public key (tls.rs: SHA-256 of the
    │                                #   SPKI, no name/date/chain check, handshake signatures still verified, ring), the WebSocket upgrade with the bearer
    │                                #   token (remote.rs) and the hello over a byte-stream pump (ws_stream.rs); `Client::close_reason` (`revoked`/`expired`/`replaced`,
    │                                #   readable once `closed()` resolves); `pair` (pair.rs: one pinned `POST /pair`, typed `PairError`, no retry); new
    │                                #   `ConnectError` variants (KeyMismatch, Unauthorized, RateLimited, DeviceLimit, ...; #1018: `TlsSetup` before any
    │                                #   network I/O, `Tls` = handshake only). Still MUST NOT depend on
    │                                #   skein-daemon. See docs/skeind-p3-design.md, "Slice 5 as built (#980)"
    ├── crates/skeind/               # The daemon binary (#795): a thin main. args.rs (--identifier,
    │                                #   --data-dir, --resource-dir, --log-dir (#798), all required, no defaults; optional --workspace-root, #981, and --link-scheme, #1093, for room links),
    │                                #   run.rs (takes the lock, then claims the socket first, attaches once built, and calls
    │                                #   `start_rooms` at its own start, #800),
    │                                #   lock_wait.rs (#1090: a held lock with nobody serving the socket is a
    │                                #   daemon still stopping; waited for up to 20 s, else refused at once),
    │                                #   seams.rs (DroppedEvents, only the in-process sink under
    │                                #   the SeqEventSink since #796: socket clients get events
    │                                #   through its subscribers; NoClient and NoCapture mean
    │                                #   "no in-process client" since #797: the ClientRouter
    │                                #   serves the socket clients, run.rs passes Daemon.clients).
    │                                #   #798: signals.rs (SIGTERM/SIGINT/SIGHUP, the Windows
    │                                #   console events), shutdown.rs (the stop sequence, exit 0),
    │                                #   logging.rs (skeind.log.* in --log-dir + stderr; a dead
    │                                #   stderr is ignored, #908). It holds
    │                                #   `<data-dir>/skeind.lock`; when another skeind has it,
    │                                #   it refuses at once if that one serves, else waits up to 20 s (lock_wait.rs). Since #977 cli/ (parse, render) runs `skeind pair [--name] [--expires]`,
    │                                #   `skeind devices` and `skeind devices revoke <id>` (#1108: also `skeind peers`, `peers rooms <id> on|off`,
    │                                #   `peers revoke <id>`) as a client of the local socket, finding the daemon by
    │                                #   `--identifier`/`--data-dir` or `SKEIND_IDENTIFIER`/`SKEIND_DATA_DIR`; skein-client is a normal dependency
    │                                #   Since #978 optional `--listen <addr:port>` (flag only; net.rs binds it and the TLS key before the
    │                                #   daemon is built); without it `skeind pair` is refused `not_listening`. The app never passes it
    │                                #   Since #994 `skeind update [--version X]` (update/: mod (PUBKEY), verify, version, package, fetch, unpack,
    │                                #   guard, install, probe, messages, run; a signed download, then binary renamed last, then `stop`; exit 3 = installed, no daemon back); see docs/skeind-p3-design.md,
    │                                #   "Slice 19 as built (#994)"
    ├── crates/skein-tray/           # The tray-icon helper (#799, D4): a `clientKind: tray` client of
    │                                #   skeind with no capabilities, its own binary `skein-tray`.
    │                                #   Pure lib modules (args, link, menu, state) plus session.rs
    │                                #   (the socket side); the thin OS shell is shell.rs + shell/.
    │                                #   Six required args: --identifier, --data-dir, --log-dir,
    │                                #   --scheme, --label, --app-exe (Open Skein starts that exe,
    │                                #   launch.rs, #918). tray-icon on the tao event loop (no Tauri,
    │                                #   no webview). Depends on skein-client and skein-proto and MUST
    │                                #   NOT depend on skein-daemon or app/src-tauri. Exits 0 when its
    │                                #   socket closes, 1 when the daemon is unreachable, 2 on bad
    │                                #   args. The app's supervisor starts it on every successful adopt
    │                                #   (#800; skipped when the build has no scheme); it takes its
    │                                #   own `<data_dir>/skein-tray.lock`. See docs/skeind-p2b-design.md,
    │                                #   "Slice 10 as built (#799)"
    ├── app/
    │   ├── src/                     # React + TS UI
    │   │   ├── App.tsx              # The root component (~750 LOC) — hook wiring
    │   │   │                        #   + layout; its own state and effects moved
    │   │   │                        #   into use*.ts hooks (#19): useRoomsStore
    │   │   │                        #   (rooms state, hydrate #167, follows the daemon,
    │   │   │                        #   archive/unarchive, `gatedRooms` from `Room.gate`),
    │   │   │                        #   useHarnessCreation, useHarnessActions,
    │   │   │                        #   useHarnessNotifications (badge/toast/OS
    │   │   │                        #   notify), useOsNotificationClicks,
    │   │   │                        #   useOpenRequests (+ openRequest.ts, #255),
    │   │   │                        #   useRoomStripNav, useKeyboardShortcuts,
    │   │   │                        #   useAppSettings, useAppWindowEffects — plus
    │   │   │                        #   paletteItems.ts and the split-out
    │   │   │                        #   components NewRoomDialog.tsx (+
    │   │   │                        #   useNewRoomForm.tsx), HarnessColumn.tsx,
    │   │   │                        #   StatusBar.tsx, AppOverlays.tsx,
    │   │   │                        #   AppChrome.tsx, notifications.tsx
    │   │   ├── LiveTerminal.tsx     # xterm.js ↔ PTY binding; asks the daemon to ensure the
    │   │   │                        #   harness runs on the record's mount key (id + restartGen
    │   │   │                        #   + launch mode, `mountKeyFor`, #759) and detaches on
    │   │   │                        #   unmount (#731, never kills); attaches the L2c event
    │   │   │                        #   adapters. Split (#19)
    │   │   │                        #   into useTerminalSpawn.ts (the mount effect — PTY
    │   │   │                        #   attach + L2c adapter attach; harnessEnsure.ts,
    │   │   │                        #   harnessMounts.ts), terminalInteractions.ts
    │   │   │                        #   (keys/clipboard/post-exit shell gate), ptyInputQueue.ts
    │   │   │                        #   (input typed while the pane attaches, replayed once
    │   │   │                        #   and in order, #950), terminalSetup.ts
    │   │   │                        #   (xterm.js Terminal + addon construction),
    │   │   │                        #   postExitShell.ts (Enter on an exited pane: the shell of
    │   │   │                        #   the room's own daemon, asked on every press, #1027),
    │   │   │                        #   useTerminalDrop.ts + terminalDrop.ts (the file-drop
    │   │   │                        #   overlay, asking the daemon's `insert` gate; a room on
    │   │   │                        #   another host refuses the drop, #991, `remoteDropRefusal`).
    │   │   │                        #   terminalPathLinks.ts + pathClick.ts (path links: resolved on
    │   │   │                        #   the room's daemon; in a remote room a click opens only in the
    │   │   │                        #   room's Files/Design harness, else a notice, never the OS
    │   │   │                        #   opener, #991). localDaemon.ts `isRemoteDaemon` is the test.
    │   │   │                        #   Since #808/#810 the widget always follows the daemon's
    │   │   │                        #   `grid` events and only proposes sizes, with no repaint
    │   │   │                        #   (terminalFrames.ts, terminalFramesWiring.ts;
    │   │   │                        #   terminalRedraw.ts = the "Redraw terminal" palette
    │   │   │                        #   item's registry)
    │   │   │                        #   A click on this build's own skein:// link in the terminal is resolved
    │   │   │                        #   in-app (ownLinkOpen.ts, #821) and handled like the OS deep link.
    │   │   │                        #   emulatorGate/ is the test-only replay gate (#793): recorded PTY output
    │   │   │                        #   replayed through a headless xterm, compared with the daemon's frames.
    │   │   ├── opencodeShellFollow.ts # Follows an opencode restarted from the post-exit
    │   │   │                        #   shell (#517): re-binds sessionId, re-points the SSE port
    │   │   ├── harnessActivity.ts   # The MIRROR of harness phase (spawning/running/idle/
    │   │   │                        #   waiting/exited), not a machine (#732): the daemon's
    │   │   │                        #   PhaseService decides (L2a idle heuristic, L2b
    │   │   │                        #   patterns, L2c adapters, #277's deferral all live in
    │   │   │                        #   skein-daemon's harness_phase/). phaseMirror.ts holds
    │   │   │                        #   the latest skein://harness-phase update per harness
    │   │   │                        #   (listen, buffer, harness_phase_snapshot, then apply
    │   │   │                        #   by seq; since #986 keyed by HarnessKey, seq per daemon,
    │   │   │                        #   an update with no `daemon` dropped); harnessActivity.ts keeps the read surface
    │   │   │                        #   (get/phaseSnapshot/subscribe/subscribeTransitions/...) over it
    │   │   │                        #   and forwards client-only inputs via phaseInput.ts
    │   │   │                        #   (harness_phase_input). Public entry + re-exports over
    │   │   │                        #   harnessActivity{Types,Constants,Labels}.ts and
    │   │   │                        #   useHarnessActivity.ts (the React hooks); Core,
    │   │   │                        #   Lifecycle, Permission, Supervisor, Io are gone
    │   │   ├── structured/          # Structured mode client side (#938): types.ts (mirrors the
    │   │   │                        #   wire types) + api.ts (`subscribeStructured`, the permission
    │   │   │                        #   and cancel wrappers, `setHarnessFrontEnd`). The view:
    │   │   │                        #   StructuredView.tsx (mounted by HarnessPaneBody for
    │   │   │                        #   frontEnd structured), transcript.ts reducer, header
    │   │   │                        #   (mode and model pickers: sessionOptions.ts,
    │   │   │                        #   OptionPicker.tsx), permission dock, prompt box, and the folder-trust
    │   │   │                        #   card (#1120: TrustCard.tsx, TrustBrings.tsx, pure trustCard.ts,
    │   │   │                        #   trust.css). useSetFrontEnd.ts (in
    │   │   │                        #   src/) sends the switch for the palette items and the
    │   │   │                        #   header button; see docs/structured-mode.md
    │   │   ├── reportedStatus/      # A room's latest `status: <state> — <task>` mail (#913), read via
    │   │   │                        #   `mail_last_status_by_room`, shown as "reported ..." on the status
    │   │   │                        #   bar chip and in the two status popovers. Display-only: never a
    │   │   │                        #   sign-off, never touches phase, dots, badges or ordering. Only the
    │   │   │                        #   room's mail-capable lead harness carries it; any later turn hides it
    │   │   ├── subagents.ts         # Read side of the live-Claude-subagent list + useLiveSubagents
    │   │   │                        #   (#276, epic #298). The daemon's registry is the
    │   │   │                        #   authority (disk is its source of truth, re-derived on
    │   │   │                        #   every attach); this serves the list from the mirror.
    │   │   │                        #   `workingCount` (excludes attach-time orphans) backs
    │   │   │                        #   #277's end-of-turn deferral, which the daemon applies.
    │   │   │                        #   backgroundTasks.ts is the same for background tasks
    │   │   ├── harnessCmd.ts        # Only `isOpencodeV2` and the Hermes profile constant
    │   │   │                        #   since #730. Harness argv is the daemon's
    │   │   │                        #   `harness_argv/` (cmd_for_kind, resume_harness,
    │   │   │                        #   with_resume_cmds, unarchive_room_transform), reached
    │   │   │                        #   through harnessArgvApi.ts (harnessArgvApply.ts was
    │   │   │                        #   deleted in #758 batch 2: unarchive is a daemon command).
    │   │   │                        #   Derived from the harness RECORD (at spawn, #752), never
    │   │   │                        #   by matching the previous argv — that pattern-matching was
    │   │   │                        #   #153/#170. Add a spawn flag there and resume keeps
    │   │   │                        #   working (#247's `--agent` is the proof: one
    │   │   │                        #   `with_agent` per arm)
    │   │   ├── agents.ts            # Which agents a kind accepts at `--agent` (#247): DTO
    │   │   │                        #   mirror of agents.rs; since #730 the verdict
    │   │   │                        #   (ok/unknown/unverified) comes from the daemon's
    │   │   │                        #   `list_harness_agents` `check`, no TS validateAgent.
    │   │   │                        #   A stored name
    │   │   │                        #   is re-checked at EVERY spawn, not only at pick time —
    │   │   │                        #   only a fresh `claude --agent X` fails loudly; resume
    │   │   │                        #   and opencode fall back silently
    │   │   ├── harnessEvents.ts     # The webview's own Claude/opencode event channels (teed
    │   │   │                        #   into the daemon's phase sink), now for non-phase
    │   │   │                        #   effects only: Claude cli_version (claudeVersionStore),
    │   │   │                        #   opencode session capture + observed agent. The Hermes
    │   │   │                        #   hook listener (harnessEventsHermes.ts) keeps session
    │   │   │                        #   capture + hermes_actions_turn_end
    │   │   ├── data.tsx             # HARNESS_KINDS registry: chip/label/desc + the
    │   │   │                        #   capability model (pty/resume/notify/agents/
    │   │   │                        #   agentSwitchable, #184 + #247 + #248) — small but
    │   │   │                        #   load-bearing. HARNESS_ORDER too
    │   │   ├── harnessAgent.ts      # What agent a harness is on, honestly worded (#248):
    │   │   │                        #   "agent X" (Claude), "started as X" / "last message
    │   │   │                        #   to Y" (opencode, from SSE user messages)
    │   │   ├── harnessModel.ts      # Which model the last turn used (#342): "opus 4.7 · last
    │   │   │                        #   turn". Pure; the store is useHarnessContextSizes.ts
    │   │   ├── harnessInput.ts      # The #238 seam's webview remnant (#41 reuses it): a
    │   │   │                        #   per-harness registry LiveTerminal fills in once its PTY
    │   │   │                        #   is live, for `insertText` (file drop) and the composer
    │   │   │                        #   draft state. Since #733 the webview writes no prompt
    │   │   │                        #   bytes: `sendPrompt` / `deliverMailNow` ask the daemon
    │   │   │                        #   (harness_send_prompt, mail_deliver_now), and the send
    │   │   │                        #   gate is the daemon's (prompt_delivery/gate.rs).
    │   │   │                        #   There is no webview gate: the read-only
    │   │   │                        #   `harness_gate_check` answers disabled-button tooltips
    │   │   │                        #   and the file drop (gateCheck.ts, sendGateHint.ts,
    │   │   │                        #   useSendGateHint.ts; re-asked on phase-mirror changes
    │   │   │                        #   and while refused). useDaemonDelivery.ts reports
    │   │   │                        #   the client-only facts (clientFacts.ts) and relays
    │   │   │                        #   skein://delivery-seam; mailHeldMirror.ts mirrors
    │   │   │                        #   skein://mail-held; useMailDisplay.ts is the display
    │   │   │                        #   half of the old useMailDelivery
    │   │   ├── types.ts             # Room / Harness / Status vocabulary; re-exports
    │   │   │                        #   harnessTypes.ts (Harness record), roomTypes.ts (Room,
    │   │   │                        #   RepoIdentity) and spawnEnvTypes.ts (mirrors
    │   │   │                        #   spawn_settings.rs), #759 split
    │   │   ├── roomCommands.ts      # Typed wrapper over `rooms_execute` for the intent
    │   │   │                        #   commands (restart, startShell, setShellClaim,
    │   │   │                        #   releaseShellClaim, ...), #759, #758
    │   │   ├── roomGate.ts          # `gatedRooms(rooms)`: the missing-folder and repo-mismatch
    │   │   │                        #   id sets, derived from the daemon's `Room.gate` (#842), plus
    │   │   │                        #   the `rooms_recheck_gate` / `rooms_confirm_same_repo` senders.
    │   │   │                        #   The webview decides neither verdict; repoIdentity.ts is gone
    │   │   ├── daemonKeys.ts        # Daemon-qualified keys (#986): branded DaemonId / RoomKey /
    │   │   │                        #   HarnessKey, runtime `<daemonId>/<id>`; build, split,
    │   │   │                        #   parse (storage, other windows) and harnessKeyOfEvent
    │   │   │                        #   (null + one warning when an event names no daemon).
    │   │   │                        #   The client Room/Harness keep the bare wire `id` and
    │   │   │                        #   gain `key` (Room also `daemon`); roomKeys.ts converts to
    │   │   │                        #   and from WireRoom/WireHarness, and a key never goes to
    │   │   │                        #   the daemon. localDaemon.ts remembers the local id from
    │   │   │                        #   the first `daemon-state` with one (resolveLocalDaemonId.ts
    │   │   │                        #   asks the shell at boot). roomCreateTarget.ts: a new room
    │   │   │                        #   goes to the active room's daemon, else the local one,
    │   │   │                        #   and the local one too when that host is not live (#989);
    │   │   │                        #   the New room form owns its own target since #990
    │   │   │                        #   (`initialNewRoomTarget`, same rule; useNewRoomTarget.ts)
    │   │   ├── newRoomHosts/        # New room's host half (#990), mostly pure: hostOptions (the
    │   │   │                        #   picker's options: local first, each enabled paired host,
    │   │   │                        #   not connected / no root / checking / error disabled with
    │   │   │                        #   a reason), hostChoice (startingFolder, worktreeRootProblem,
    │   │   │                        #   targetProblem), hostPaths (`isUnderRoot`, lexical), scopedMemory
    │   │   │                        #   (`NewRoomMemory.hosts`, per daemon id; local stays top level)
    │   │   ├── hostFolder/          # HostFolderPicker (#990, D14): a remote host's checkouts
    │   │   │                        #   (`workspaces_list`) first, Browse (`workspaces_browse`)
    │   │   │                        #   second, never above the root; useRoomFolderPick serves
    │   │   │                        #   MissingFolderCard and RepoMismatchCard for remote rooms.
    │   │   │                        #   Local rooms keep the native dialog
    │   │   ├── hosts/               # Settings > Hosts and the host selector (#987): useHosts (the
    │   │   │                        #   `hosts_*` commands, re-list on `skein://hosts-changed`, remote
    │   │   │                        #   `daemon-state` applied by id; workspaces.ts and
    │   │   │                        #   useHostWorkspaceRoot (#990: the `workspaces_*` wrappers; Settings'
    │   │   │                        #   Default agents ask a remote host about its root)), hostsModel (form checks, status
    │   │   │                        #   text per state, which button), SettingsHosts/HostRow/
    │   │   │                        #   HostPairForm. hostVersion.ts = the pure app/skeind version
    │   │   │                        #   comparison for Hosts and Status (#1079). The daemon pages (settings/pages/AgentsPage,
    │   │   │                        #   ContextPage, EnvironmentPage) follow the host selector
    │   │   │                        #   (SettingsHostSelect) at the head of the daemon group in the
    │   │   │                        #   Settings section list, shown only while a
    │   │   │                        #   host is enabled; a remote target loads that daemon's settings
    │   │   │                        #   (useRemoteSettings) and every panel command names it
    │   │   │                        #   (`useSettingsInvoke`); the branch template and
    │   │   │                        #   `default_agents_import` stay local. Since #989: hostsStore +
    │   │   │                        #   appHostsStore (the one host-list store Settings and the
    │   │   │                        #   rooms store share), hostPresence (state -> live / hidden /
    │   │   │                        #   dimmed + the card kinds and wording, the status segment),
    │   │   │                        #   roomListCache (D6: `{id, name, repoRoot?}` per host in
    │   │   │                        #   localStorage `skein:hostRooms:<daemonId>`, nothing else),
    │   │   │                        #   hostRooms (load / stub / drop / forget) + hostRoomsRunner
    │   │   │                        #   (loads, retries 1/2/5 s then 5 s, cache writes),
    │   │   │                        #   presenceWithLoad, offlineRoom (`isOfflineRoom`, the one
    │   │   │                        #   rule), hostDimming, HostUiContext, HostCardView
    │   │   │                        #   (the raw state message is `HostCard.detail`, its own muted
    │   │   │                        #   line), HostsStatusSeg; the status bar shows no branch or
    │   │   │                        #   cwd for an offline room. daemonGone.ts (src/):
    │   │   │                        #   `quietWhenDaemonGone` keeps unmount cleanup calls
    │   │   │                        #   (git_watch_stop, harness_detach, events detach) from
    │   │   │                        #   raising rejections once a host's daemon is gone. A disabled host is hidden, not dimmed.
    │   │   │                        #   Since #988: hostBadge (`hostBadgeText`) + HostBadge on top-row room and
    │   │   │                        #   group tabs of a non-local daemon (not second-row GroupRow tabs), HostDevices + devicesModel
    │   │   │                        #   (the per-host devices list with revoke, connected hosts only)
    │   │   ├── prefsKeyMigration.ts # Rewrites bare room/harness ids in lastActiveRoom,
    │   │   │                        #   designPicks, rightPaneTabs, dockedDesign and the
    │   │   │                        #   `liveContext:layout:<key>` items to local-daemon keys at
    │   │   │                        #   main-window boot, before render (main.tsx). Per entry
    │   │   │                        #   and idempotent, no done-marker; skipped until the local
    │   │   │                        #   daemon's id is known
    │   │   ├── roomsProjection.ts   # The webview's rooms state, a pure projection (#758 batch 5):
    │   │   │                        #   events buffer during a load, the load's event seq is the
    │   │   │                        #   watermark, later events apply in arrival order. roomsWire.ts
    │   │   │                        #   = inbound types + event name; roomChanges.ts =
    │   │   │                        #   `applyRoomChanges`; useRoomsProjection.ts = the
    │   │   │                        #   `skein://rooms-changed` listener, the flusher, the page hide flush.
    │   │   │                        #   Since #986 one slot per daemon (hydrating flag, queue,
    │   │   │                        #   watermark); an event is read by its top-level `daemon`
    │   │   │                        #   and an untagged one is dropped with a warning. Events queue
    │   │   │                        #   only between that daemon's `begin` and `finish`; one from a
    │   │   │                        #   daemon with no slot is dropped (its load covers it).
    │   │   │                        #   Since #989 `replace(daemon, rooms)` swaps one daemon's
    │   │   │                        #   rooms (stubs, or none) and closes its slot, and
    │   │   │                        #   `setHostOrder` keeps local rooms first, then each host's
    │   │   │                        #   in host-list order. useHostRooms.ts (called by
    │   │   │                        #   useRoomsStore) wires the host list, the projection and
    │   │   │                        #   hosts/hostRoomsRunner; roomReorderGuard.ts refuses a
    │   │   │                        #   reorder for an offline host
    │   │   ├── pendingRooms/        # New room while its worktree is created (#449), client-only:
    │   │   │                        #   pendingRooms.ts (the job store), pendingView.ts (which
    │   │   │                        #   placeholder shows and which room is on screen),
    │   │   │                        #   usePendingRooms.ts, AppLayout.tsx, PendingRoomTab /
    │   │   │                        #   PendingRoomCard, pendingCardText.ts (wording),
    │   │   │                        #   pendingShortcuts.ts (what the hidden room ignores)
    │   │   ├── roomLifecycleCommands.ts # Room lifecycle command builders + `request*` helpers
    │   │   │                        #   (rename, reorder, create, archive, unarchive, delete,
    │   │   │                        #   retire, repoint), #758 batch 2. roomPatch.ts =
    │   │   │                        #   `patchRoom`, retries `stale_revision` via `rooms_list`;
    │   │   │                        #   roomReorder.ts = the pure drag-reorder decision
    │   │   ├── harnessLifecycleCommands.ts # Harness lifecycle builders + `request*` helpers
    │   │   │                        #   (add, close, rename, reorder), #758 batch 3;
    │   │   │                        #   batch 4 added setActiveHarness (`switchActiveHarness`).
    │   │   │                        #   `patchHarness` (roomPatch.ts) shares `patchRoom`'s
    │   │   │                        #   stale-revision retry; harnessReorder.ts = the pure
    │   │   │                        #   tab-drag decision; waitForHarness.ts = the bounded
    │   │   │                        #   wait for an added record to reach state
    │   │   ├── viewFieldWrites.ts   # Senders for the view marks (#758 batch 4): a harness's
    │   │   │                        #   `pendingNotifications` badge (PatchHarness) and a room's
    │   │   │                        #   `attention` clear (PatchRoom), from the pure decisions
    │   │   │                        #   `pendingPatch` / `attentionClearPatch`; no echo, a gone
    │   │   │                        #   harness or room is a quiet no-op; tracks badge sets in flight (3 s max).
    │   │   │                        #   Since #986 keyed by HarnessKey / RoomKey
    │   │   ├── requestedActiveHarness.ts # The last active harness the webview ASKED for, per room
    │   │   │                        #   (#758 batch 4): send-side memory, never rendered; ends on the
    │   │   │                        #   event, a refusal or 3 s (the on-view clear re-checks then). Switch skip, Mod+Tab and the on-view
    │   │   │                        #   badge clear read it, because state follows the daemon's event.
    │   │   │                        #   Keyed by RoomKey / HarnessKey since #986
    │   │   ├── todos/todoWrites.ts  # `createTodoWriter` (#758 batch 4): room todos as a
    │   │   │                        #   whole-list PatchRoom through a per-room serial queue
    │   │   │                        #   (no echo, so a second write would clobber the first),
    │   │   │                        #   waiting (25 ms, 3 s) for state to show each sent list
    │   │   ├── roomGroups.ts        # Pure room-group model (#76), a two-level strip: group
    │   │   │                        #   key = (daemon, normalized Room.repoRoot) since #986 (roomSegments.ts),
    │   │   │                        #   the main checkout; roomDrop.ts refuses a cross-daemon drop;
    │   │   │                        #   the main room leads. buildStrip → top-level
    │   │   │                        #   StripSegment[] (plain room, or a group = lead +
    │   │   │                        #   members); allRoomOrder/segmentOfRoom/topLevelTarget
    │   │   │                        #   for keyboard nav and a top-tab click; resolveTopDrop
    │   │   │                        #   (top row, whole segments) and resolveRowDrop (second
    │   │   │                        #   row, members only) replace the old single
    │   │   │                        #   resolveRoomDrop — no shim, useRoomStripNav.ts's
    │   │   │                        #   reorderRoom picks between them itself. Table-tested,
    │   │   │                        #   no React
    │   │   ├── components.tsx       # Shared atoms (HChip, StatusDot, tabs). The two-step
    │   │   │                        #   harness picker (kind, then agent for the kinds
    │   │   │                        #   that take one) moved to HarnessPicker.tsx (#19),
    │   │   │                        #   re-exported here unchanged
    │   │   ├── RoomStrip.tsx        # The two-level room strip (#76), rewritten from a
    │   │   │                        #   rejected single-row-with-collapse first draft: `RoomStrip`
    │   │   │                        #   is the TOP row, one tab per StripSegment — a plain
    │   │   │                        #   room unchanged, a group rendered as its own `GroupTab`
    │   │   │                        #   (aggregate status/badge, room count, "main · N
    │   │   │                        #   worktrees", no close button — same tab shape, not a
    │   │   │                        #   bordered wrapper). `GroupRow` is the SECOND row —
    │   │   │                        #   main pinned first (real tab, or a dimmed placeholder
    │   │   │                        #   when it isn't open), then members — mounted by
    │   │   │                        #   App.tsx only when the active room's segment IS a
    │   │   │                        #   group (`segmentOfRoom`); a lone-room repo never grows
    │   │   │                        #   one. No collapse state anywhere any more.
    │   │   │                        #   `lastUsedByGroup` (useRoomStripNav.ts, in-memory
    │   │   │                        #   only) is what a top-level click/Alt+N returns to
    │   │   ├── shortcuts.ts         # ALL keyboard shortcuts: one platform-agnostic BINDINGS
    │   │   │                        #   table (#151); LiveTerminal swallows via isAppShortcut
    │   │   ├── settings/            # The Settings dialog (#1036, epic #1035): SettingsDialog.tsx = shell
    │   │   │                        #   with a section list and one page at a time (visited pages stay
    │   │   │                        #   mounted until close); pages.ts = the page registry (id, label,
    │   │   │                        #   group) the section list and later the palette read;
    │   │   │                        #   daemonTarget.tsx = the host target the daemon pages follow;
    │   │   │                        #   SettingsSectionList.tsx = the two groups, host selector at the
    │   │   │                        #   daemon group's head; pageComponents.tsx = page id -> page;
    │   │   │                        #   dialogProps.ts, initialPage.ts; pages/ = one file per page
    │   │   │                        #   Since #1040 the Environment page is cards (useEnvDraft.ts = the one
    │   │   │                        #   draft with Save / Discard; Env*Card.tsx); its profile and variable
    │   │   │                        #   lists expand one entry in place (EnvListRow.tsx, #1049; pure
    │   │   │                        #   logic in envLists.ts, PATH is one textarea; envSave.ts
    │   │   │                        #   keeps other sections' values fresh on Save); the Tools page
    │   │   │                        #   (SettingsTools.tsx) and the "What Skein injects" card
    │   │   │                        #   (SettingsInjection.tsx) save on toggle through
    │   │   │                        #   spawnEnv/useInstantSetting.ts (load, patch one field, whole-settings
    │   │   │                        #   save, refused while settings.json is unreadable; no wire change);
    │   │   │                        #   the Environment save takes those fields from a fresh load
    │   │   │                        #   settings/prompts/ (#1062) = the Prompt library page: one card,
    │   │   │                        #   a collapsed row per prompt that opens in place (PromptList,
    │   │   │                        #   PromptRow, *Fields.tsx, useDraft = save on blur and unmount,
    │   │   │                        #   promptList.ts = the pure row model)
    │   │   │                        #   Since #1063 the Context page saves as edited: ContextLimitDetail.tsx =
    │   │   │                        #   the expanded row of the per-agent limits table, contextLimitsDraft.ts =
    │   │   │                        #   the pure draft rules (last valid rule per row), useContextLimitsDraft.ts
    │   │   │                        #   = the draft and when it writes, useContextWrite.ts = the read, patch,
    │   │   │                        #   save write; ../pendingValue.ts = what a field last asked to have saved
    │   │   ├── ReopenRoomModal.tsx  # Archived-rooms browser (close = archive, never delete)
    │   │   ├── FilesBody.tsx        # Files pillar B (#185): CodeMirror 6 buffers, save +
    │   │   │   FileTree.tsx         #   write; editor.ts = CM setup; FileTree = dir listing;
    │   │   │   editor.ts            #   filesRegistry = per-harness dirty-buffer registry
    │   │   │   filesRegistry.ts     #   EVERY destroy path (close harness/room/window) must
    │   │   │                        #   consult it — unsaved text lives only in memory
    │   │   ├── mdPreview/           # Markdown preview for the Files harness (#861): unsaved
    │   │   │                        #   buffer → markdown-it → DOMPurify → innerHTML, then
    │   │   │                        #   link/image/Mermaid enhancers on the live DOM. Two rules
    │   │   │                        #   not to break: the renderer never emits href/src, and
    │   │   │                        #   HTML reaches the DOM only through the two sanctioned
    │   │   │                        #   sinks (paintMarkdown, the Mermaid SVG), each behind
    │   │   │                        #   DOMPurify. See docs/markdown-preview.md
    │   │   ├── SpawnEnvPanel.tsx    # Settings UI for the harness spawn environment (#197)
    │   │   ├── CliShimPanel.tsx     # Settings → Command line: install the `skein` command (#255)
    │   │   ├── CommandPalette.tsx / statusPopover.ts / Splitter.tsx /
    │   │   │   useFocusRestore.ts / prefs.ts (localStorage UI prefs) / styles.css
    │   │   └── liveContext/         # Right-pane card stack (issue #80): store.ts (backfill
    │   │                            #   500 + live tail of harness-action events, room-scoped),
    │   │                            #   LiveContext.tsx + CardStack (chrome, per-room layout),
    │   │                            #   ActivityCard/feedItems/rows/toolRows/Row/ResultPreview
    │   │                            #   (feed), RoomSubtitle, PlanCard/plan.ts (todo reducer;
    │   │                            #   merges all harnesses in the room — accepted),
    │   │                            #   useGitBranchWatcher, payload.ts (all payload-shape
    │   │                            #   divergence lives here). review.ts survives the Diff
    │   │                            #   card: accept/reject + attributeHunks (#211 D4).
    │   │                            #   diff.ts is only the render shape + the two harness
    │   │                            #   patch parsers
    │   │   ├── RightPane.tsx        # The right pane's tab strip (#212): Live Context ⇄ Review.
    │   │   │                        #   Both stay mounted (display:none), Mod+R toggles. The
    │   │   │                        #   named seam movable panes will need
    │   │   └── review/              # The review surface (#212, epic #52 B). api.ts (DTO mirror
    │   │                            #   of review_surface.rs + invoke wrappers), ReviewPane
    │   │                            #   (scope switch/orchestration) + ReviewHeader.tsx (#19:
    │   │                            #   base picker, scope switch, counts, accept-all/nudge/
    │   │                            #   sign-off controls, split out of ReviewPane.tsx),
    │   │                            #   FileList, CommitList, DiffBody (one unified-diff
    │   │                            #   renderer for all three scopes, hover-to-comment,
    │   │                            #   shift-click to extend), Thread (threads + composer),
    │   │                            #   useReviewData (scope/file fetch + worktree watcher +
    │   │                            #   useSignoff), signoff.ts + SignoffControl (#214: the
    │   │                            #   sign-off control, three states — none/approved/
    │   │                            #   lapsed. Skein records the approval; the AGENT lands),
    │   │                            #   nudges.ts (#238: the header Nudge button's three
    │   │                            #   fixed prompts, picked by sign-off state + open count)
    │   └── src-tauri/               # Tauri Rust shell
    │       ├── src/lib.rs           # Entry point (#456): plugin chain (order is behaviour)
    │       │                        #   + the one generate_handler! list, grouped by module
    │       ├── src/setup.rs + setup/ # setup() in order: logging (daily-rotating file in
    │       │                        #   app_log_dir() + stderr, RUST_LOG overrides), managed
    │       │                        #   state, window, macOS menu. Since #800 there is no
    │       │                        #   embedded daemon, no agent-API/design server and no
    │       │                        #   instance lock here: setup/connect.rs starts the first
    │       │                        #   connect to skeind and waits at most 10 s, and never
    │       │                        #   fails (the app opens with a banner if skeind is down)
    │       ├── src/daemon_conn/     # Connect, adopt, reconnect, stop/start behind injected
    │       │                        #   `Seams` (#800). launcher.rs (`ProcessLauncher`: spawns
    │       │                        #   skeind, and skein-tray unless the build has no scheme),
    │       │                        #   supervisor.rs (`connect_or_start`: connect, else start
    │       │                        #   skeind and poll up to 30 s; `adopt` checks the build,
    │       │                        #   subscribes, installs the `SocketLink`, starts the tray),
    │       │                        #   reconnect.rs (a crash re-runs connect-or-start, so a
    │       │                        #   killed skeind is replaced by a new one), restart.rs, lifecycle.rs, state.rs
    │       │                        #   (`DaemonState`, `skein://daemon-state`), stopping.rs
    │       │                        #   (`skein://daemon-stopping`: the local one goes `Stopped`, no reconnect
    │       │                        #   until an explicit start; a remote one is retried like a
    │       │                        #   lost link, #1028), swap_link.rs (one daemon's
    │       │                        #   swappable link slot), process.rs (ends a daemon by
    │       │                        #   pid from `<data_dir>/skeind.pid`). Since #985 the managed
    │       │                        #   state is set.rs's `DaemonSet`: one `Supervisor` per daemon
    │       │                        #   (own link, state, subscription, generation, reconnect);
    │       │                        #   `resolve(daemon)`: none = local, an id = local if its hello
    │       │                        #   said so, else a remote entry, else "unknown daemon <id>".
    │       │                        #   `DaemonKind` (mod.rs): `Local` (exact build string, may
    │       │                        #   start skeind and the tray, stop/restart) or `Remote
    │       │                        #   { daemon_id }` (protocol match only, never launched, no
    │       │                        #   tray, stop/restart refused). `add_remote` is called by the
    │       │                        #   host service (#987; it shuts down a same-id supervisor,
    │       │                        #   `remove_remote` ends one for good). remote.rs (#987): the
    │       │                        #   remote failure table (`classify_remote`, exhaustive over
    │       │                        #   `ConnectError`), backoff 1/2/5/10/30 s with a rate limit's
    │       │                        #   `Retry-After` as floor, `connect_remote`, `shut_down`.
    │       │                        #   state.rs `DaemonState::Refused { reason: RefusedReason, .. }`
    │       │                        #   (revoked, expired, unauthorized, keyMismatch, deviceLimit,
    │       │                        #   wrongDaemon, noToken, badEndpoint (#989: an `InvalidEndpoint`), tlsSetup (#1018)):
    │       │                        #   terminal, never retried by the app; only `failed` retries by
    │       │                        #   itself (`Tls` too: handshake only since #1018). launcher.rs `remote_seams`
    │       │                        #   (no launcher, no tray). tagging.rs `DaemonTagged`: every
    │       │                        #   forwarded event gets a top-level `daemon` (the id)
    │       ├── src/hosts/           # Remote hosts (#987), Tauri-free except app.rs: model (`HostEntry`,
    │       │                        #   address/port validation), store (`hosts.json` in the app
    │       │                        #   data dir, seven fields, NO token; a corrupt file is kept as
    │       │                        #   an error and never overwritten), keychain (`TokenStore`,
    │       │                        #   `OsKeychain` over the `keyring` crate: service = bundle
    │       │                        #   identifier, account = daemon id, `probe` before a pairing
    │       │                        #   code is spent, no file fallback), pair_error (`HostError`
    │       │                        #   codes), service (`HostService` over the `Pairer`,
    │       │                        #   `Connections` and `TokenStore` seams: pair, enable, remove,
    │       │                        #   retry, `start_enabled`), app (the real seams + `init`, called
    │       │                        #   from setup.rs after `connect::daemon`). Event
    │       │                        #   `skein://hosts-changed` (no payload). See docs/skeind-p3-design.md,
    │       │                        #   "Slice 12 as built (#987)" and docs/explainers/hosts-pairing.html
    │       ├── src/daemon_proc.rs   # Finds the helpers beside the app exe (the
    │       │                        #   `bundle.externalBin` names), builds argv, spawns them
    │       │                        #   detached (`std::process::Command`, not Tauri's sidecar
    │       │                        #   API). On a macOS bundle the tray is the exception: it
    │       │                        #   lives in `Contents/Helpers/` (#917; an NSApplication in
    │       │                        #   `Contents/MacOS/` hijacks Finder/Dock reopen).
    │       │                        #   `app/scripts/build-sidecars.mjs` builds them
    │       │                        #   into the gitignored `binaries/` (+ `macos-helpers/`)
    │       ├── src/commands.rs +    # The shell's own commands by domain: pty, harness
    │       │   commands/            #   events, hermes work, harness log rows, rooms, fs,
    │       │                        #   git, spawn env, app. Since #794 the 100 daemon-bound
    │       │                        #   ones are forwarders with the same name and params:
    │       │                        #   build a `Request`, send it over the managed `Link`
    │       │                        #   (commands/link.rs; since #800 the socket link);
    │       │                        #   since #985 each takes an optional `daemon` through
    │       │                        #   `DaemonArg` (absent/null = local; since #986 the webview
    │       │                        #   passes it on every room-, harness- and folder-bound call);
    │       │                        #   commands/daemon.rs: `daemon_state`, `daemon_status`,
    │       │                        #   `daemon_stop`, `daemon_start`, `daemon_restart` (also
    │       │                        #   `daemon`; the state event and command carry `daemonId` and
    │       │                        #   `isLocal`); commands/structured.rs
    │       │                        #   (#938): structured_attach (the stream), _detach,
    │       │                        #   _permissions, _permission_answer, _cancel_turn,
    │       │                        #   _folder_trust, _folder_trust_accept (#1120);
    │       │                        #   commands/hosts.rs (#987, shell-only, errors are `HostError`):
    │       │                        #   hosts_list, hosts_pair, hosts_set_enabled, hosts_remove,
    │       │                        #   hosts_retry; commands/devices.rs (#988): devices_list,
    │       │                        #   devices_revoke; commands/workspaces.rs (#990): workspaces_list,
    │       │                        #   workspaces_browse (forward the daemon's `workspaces` requests);
    │       │                        #   commands/telemetry.rs (#344): telemetry_rollup
    │       ├── (pty/)               # Moved to crates/skein-daemon (#581), re-exported here at
    │       │                        #   the old path (commands/pty.rs keeps the Tauri wrappers).
    │       │                        #   PtyManager (portable-pty); 4 threads per spawn (reader +
    │       │                        #   frame scheduler + writer + waiter — the waiter is
    │       │                        #   load-bearing on Windows ConPTY; #171 split the reader
    │       │                        #   from the batching and gave stdin its own thread
    │       │                        #   so a wedged child can't block write/resize/kill; since
    │       │                        #   #810 every PTY has a FrameHub, one engine and N viewers)
    │       ├── pty/procscan.rs      # (in skein-daemon, #581) Scans a PTY's own process descendants (#517): finds an
    │       │                        #   opencode TUI restarted from the post-exit shell
    │       ├── pty/priority.rs      # (in skein-daemon, #581) Applies `SpawnSettings.lower_harness_priority` right after
    │       │                        #   spawn, because portable-pty exposes no creation flags;
    │       │                        #   anything the child starts before the call keeps normal
    │       │                        #   priority
    │       ├── pty/tree.rs          # (in skein-daemon, #190) Attaches the child's process tree right after
    │       │                        #   spawn; `PtyManager::kill` / `terminate_bound` end it. Same
    │       │                        #   after-spawn window as priority: what the child starts
    │       │                        #   before the attach is outside the tree
    │       ├── src/git.rs           # Moved to crates/skein-daemon (#581), re-exported here at
    │       │                        #   the old path: DTOs + `_impl` logic over skein-git;
    │       │                        #   Tauri wrappers stay in commands/git.rs; GitError → String
    │       ├── src/{watcher,db,       # Moved to crates/skein-daemon (#580), re-exported here
    │       │    spawn_env,            #   at the old path. watcher: notify-debouncer-mini, 200 ms,
    │       │    spawn_settings,       #   .git/ deliberately unfiltered. db: rusqlite — rooms
    │       │    room_paths}           #   (table `sessions` — legacy name), harness_events,
    │       │                        #   harness_actions, review_baselines (#211),
    │       │                        #   sessions_quarantine; WAL + .bak/.bak.1 snapshots (#167).
    │       │                        #   spawn_env: PATH/env merge for harness PTYs (#72, #192,
    │       │                        #   #197, #207): login-shell probe, host-terminal identity
    │       │                        #   stripping, PATHEXT resolution before portable-pty.
    │       │                        #   spawn_settings: persisted user overrides for it.
    │       │                        #   room_paths: the one path → room matcher, shared with the
    │       │                        #   agent API's find_rooms_for_path (#354); String-only,
    │       │                        #   callers that can touch disk canonicalize first
    │       ├── src/fs.rs            # Moved to crates/skein-daemon (#581), re-exported here at
    │       │                        #   the old path: list_dir + read/write_file_text `_impl`s
    │       │                        #   (wrappers in commands/fs.rs) — LIVE, called by
    │       │                        #   FileTree/FilesBody since #185. write returns an mtime
    │       │                        #   token for staleness. Paths are scoped to the rooms:
    │       │                        #   `ensure_room_scope` canonicalizes and requires a room
    │       │                        #   cwd as prefix (#174)
    │       ├── src/harness_config.rs # Moved to crates/skein-daemon (#581), re-exported here at
    │       │                        #   the old path. What Skein injects at spawn so an agent CLI finds the
    │       │                        #   #213 review API (#215): `--plugin-dir` for Claude Code,
    │       │                        #   OPENCODE_CONFIG for opencode, both session-scoped and
    │       │                        #   ADDITIVE — the user's own plugins and config are
    │       │                        #   untouched, and NOTHING is written into the worktree.
    │       │                        #   No bound endpoint = no injection, or the config would
    │       │                        #   interpolate a variable that isn't set
    │       ├── harness-config/      # The bundle those two point at, shipped as a Tauri
    │       │   claude-plugin/       #   resource (see tauri.conf.json `resources`):
    │       │   opencode/            #   .claude-plugin/plugin.json + .mcp.json + a lazily
    │       │                        #   loaded skein-review SKILL.md; opencode.json
    │       │                        #   (v1) + opencode.v2.json (v2, #695)
    │       ├── src/agents.rs        # Moved to crates/skein-daemon (#581), re-exported here at
    │       │                        #   the old path. DTO layer over the crate's agent discovery (#246), plus
    │       │                        #   the two things it can't do: resolve the program the way
    │       │                        #   a real spawn does, and pass #215's --plugin-dir so the
    │       │                        #   list matches what the spawn will accept
    │       ├── src/resume.rs        # The 6 #[tauri::command] wrappers over the
    │       │                        #   session-existence probes, which live in skein-daemon
    │       │                        #   (as does profile_db, since #581)
    │       ├── src/open_request.rs  # Opening a folder from outside Skein (#255): argv / link
    │       │                        #   parsing, the pending slot, and path → room resolution;
    │       │                        #   also `<scheme>://room/<id>[?daemon=<id>][&harness=<id>]` links (#812; #986:
    │       │                        #   `OpenTarget::Jump` carries the link's daemon, else the local one's,
    │       │                        #   unchecked in Rust; now open_request/), and
    │       │                        #   `open_request_resolve_link` (#821) resolving one clicked in a terminal
    │       ├── src/design_forward/  # The design preview tunnel (#992): `DesignForward` (managed in setup.rs), a loopback HTTP
    │       │                        #   server on `127.0.0.1` bound on first use. A remote room's `design_preview_base` returns its URL
    │       │                        #   `/preview/<token>/` (rebinds if its task ended; one 256-bit token per (daemon, room), tokens.rs; the daemon and room come
    │       │                        #   from the token only); `Host` must be its own address (DNS rebinding). serve.rs pulls each file with
    │       │                        #   `design.fetch` pages of 1 MiB; a digest/length change restarts once, over 32 MiB, a bad page or a status outside 200-599 (not 204/304) is
    │       │                        #   502. The local daemon keeps its direct URL; removing a host forgets its tokens. A remote daemon is
    │       │                        #   still served no client calls (`design.*`, `files.dirty`, capture)
    │       ├── src/terminal_paths.rs # Terminal path links (#704, #991): `resolve_terminal_paths` answers the
    │       │                        #   local daemon on this disk (not scoped to rooms) and forwards `fs.resolvePaths` for a
    │       │                        #   remote one; `open_terminal_path` (the OS opener) is refused `local_only` for any
    │       │                        #   daemon but the local one. `files_path_in_room` is a forwarder in commands/fs.rs
    │       ├── src/cli_shim.rs      # The `skein` sh script Settings installs in ~/.local/bin
    │       ├── src/review.rs        # Moved to crates/skein-daemon (#581) with review/discovery.rs;
    │       │                        #   the app keeps review.rs (re-export) + review/commands.rs
    │       │                        #   (4 Tauri wrappers). REVIEW_CHANGED_EVENT lives in
    │       │                        #   skein_daemon::review, re-exported by the daemon's agent_api/state.rs.
    │       │                        #   Baseline capture + the baseline commands (#211).
    │       │                        #   Captures from the HEAD blob the moment a LIVE patch
    │       │                        #   row lands — never on backfill, where HEAD has moved
    │       ├── src/review_surface.rs # Module root (glob re-export). Everything except
    │       │   + review_surface/    #   commands.rs moved to crates/skein-daemon (#581); the app
    │       │                        #   keeps commands.rs (15 Tauri commands);
    │       │                        #   element_agent_tests.rs moved too (#582).
    │       │                        #   The review the user reads (#212): scope (branch /
    │       │   {dto,git,anchoring,  #   commit / pending), per-file diff, and the nine
    │       │    query,write,        #   thread+comment commands. Split by the question a
    │       │    commands}.rs        #   reader has, not by layer — dto = what the frontend
    │       │                        #   receives, git = what the scope covers, anchoring =
    │       │                        #   where a thread sits NOW (re-matched on every file
    │       │                        #   open, new position written back, anchor text never),
    │       │                        #   query/write = the command logic, commands = the
    │       │                        #   Tauri boundary and nothing else.
    │       │   + signoff.rs         #   signoff = has the reviewer approved (#214), keyed to
    │       │                        #   the head_sha it approved — a later commit makes it
    │       │                        #   STALE rather than silently covering unread work
    │       ├── src/agent_api.rs +   # Moved to crates/skein-daemon/src/agent_api/ (#582); the
    │       │   agent_api/commands.rs #  app keeps a re-export and commands.rs (4 Tauri
    │       │                        #   wrappers; the mail logic is the daemon's
    │       │                        #   verbs/mail.rs `unread_mail_impl` /
    │       │                        #   `last_status_by_room_impl`). Layout below is the
    │       │                        #   daemon's: {state,auth,verbs/,mcp,http/,client,
    │       │                        #   *_tests}.rs
    │       │                        #   The agent-facing review API (#213, epic #52 D8):
    │       │                        #   an axum server on 127.0.0.1:<ephemeral> inside
    │       │                        #   skeind (since #800), exposed as MCP over HTTP so Claude
    │       │                        #   Code and opencode both consume it. verbs = the nine
    │       │                        #   agent verbs (list/get_comment/get_diff/reply/
    │       │                        #   mark_addressed/review_status, #327's
    │       │                        #   send_message/read_messages mailbox, and #330's
    │       │                        #   create_room), plus #411's close_room (archive,
    │       │                        #   creator-only, once signed off) and open_harness/
    │       │                        #   close_harness, and the design-pane verbs
    │       │                        #   (list_design_harnesses, get_design_state,
    │       │                        #   open_design_entry, set_design_device, show_element,
    │       │                        #   invoke_element, show_changes, and #552's
    │       │                        #   get_design_screenshot / show_design_pane), which drive
    │       │                        #   the room's own design harnesses and never switch
    │       │                        #   rooms — and NO resolve, NO approve, and NO
    │       │                        #   way to actually destroy a room (archive_room,
    │       │                        #   remove_worktree, delete_room), all refused BY
    │       │                        #   NAME; auth = the per-room bearer token, which IS
    │       │                        #   the scope.
    │       │                        #   See docs/agent-api.md
    │       ├── src/harness_events_claude.rs    # Moved to crates/skein-daemon (#581), re-exported
    │       │                                   #   here at the old path, as are the other
    │       │                                   #   harness_events_*, harness_actions_*, harness_
    │       │                                   #   action_event and harness_work_hermes (the
    │       │                                   #   app keeps harness_actions_hermes.rs, 3 Tauri
    │       │                                   #   commands). JSONL tail → ClaudeEvent (L2c-1). Since #276,
    │       │                                   #   tails every `subagents/agent-*.jsonl` sidecar
    │       │                                   #   alongside the main file on the same debouncer,
    │       │                                   #   re-deriving the live set from disk on every
    │       │                                   #   attach — SubagentStart/ToolResult/End, plus one
    │       │                                   #   `subagent_end` harness_actions row per finish.
    │       │                                   #   `SubagentStart.initial` (#277) is true only
    │       │                                   #   for the disk-seeded attach batch, never a
    │       │                                   #   live start
    │       ├── src/harness_events_opencode.rs  # SSE client → OpencodeEvent (L2c-2)
    │       ├── src/harness_actions_claude.rs   # JSONL → harness_actions rows (#80)
    │       ├── src/harness_actions_opencode.rs # SSE/opencode.db → harness_actions rows (#80)
    │       ├── src/tauri_event_sink.rs, tauri_stream_sink.rs, tauri_client.rs
    │       │                                   # The Tauri impls of the skein-daemon seams (#577,
    │       │                                   #   #578): EventSink = broadcast events,
    │       │                                   #   StreamSink<T> = a stream one call opens (the
    │       │                                   #   Paths seam is a plain struct built by skeind
    │       │                                   #   since #800; tauri_paths.rs is gone).
    │       │                                   #   tauri_client.rs (#582) adds
    │       │                                   #   TauriClientRequests + TauriWebviewCapture, the
    │       │                                   #   daemon's ClientRequests / WebviewCapture seams.
    │       │                                   #   See docs/skeind-event-sink.md,
    │       │                                   #   skeind-stream-sink.md and skeind-paths.md
    │       ├── src/socket_link.rs, socket_events.rs, socket_calls.rs # The production path since #800: a DaemonLink over skein-client's Client (#795;
    │       │                                   #   #796: streams via socket_link/forward.rs, and
    │       │                                   #   request_now, blocking up to 10 s) and a daemon
    │       │                                   #   event subscription forwarded into the app's
    │       │                                   #   EventSink; socket_calls.rs answers the daemon's
    │       │                                   #   `design.*`, `files.dirty` and screenshot client calls
    │       │                                   #   (#985: per connection, with that daemon's id; pending
    │       │                                   #   calls keyed by (daemon id, call id); `agent-request`
    │       │                                   #   carries `daemon`, echoed in `agent_request_complete`).
    │       │                                   #   socket_link/page_streams.rs (#902) registers every forwarder;
    │       │                                   #   the main page's boot calls `page_streams_reset`, which aborts
    │       │                                   #   them so StreamClose reaches the daemon
    │       └── src/harness_action_event.rs     # "harness-action" live broadcast (live rows only)
    ├── docs/
    │   ├── audit-2026-07-03.md      # Full-codebase audit; §5 = structural backlog. Predates
    │   │                            #   the #52 review decisions — see Roadmap above
    │   ├── agent-api.md             # The #213 agent API: verbs, headers, error codes, and
    │   │                            #   how #215 gets it in front of each harness
    │   ├── context-limit-nudge.md   # The context-limit nudge (#689): rules, per-agent limits (#843), rechecks, flow
    │   ├── plan-usage.md            # The plan-usage status bar segment (#900): source, injection, windows, limits
    │   ├── markdown-preview.md      # The Files Markdown preview (#861): pipeline, security model, limits
    │   ├── backlog.md               # Parked ideas (read before adding to any plan)
    │   ├── remote-harness.md        # The `remote` harness kind (#568): ssh + tmux, no daemon;
    │   │                            #   what works, what is lost. Argv builder: harness_argv/remote.rs in skein-daemon (#730)
    │   ├── skeind-host.md           # Host setup for a headless skeind (#993): package, login, systemd/launchd, `skeind update` (#994) and the manual fallback
    │   ├── remote-mode.md           # The user doc for remote mode (#995): security model, pairing, host states, the release-notes rule for PROTO_VERSION bumps
    │   ├── remote-mode-acceptance.md # The live acceptance record for #585 (2026-12-20): each acceptance line, keepalive and reconnect measurements, findings
    │   ├── explainers/              # Single-file HTML explainers (inline CSS and SVG, light and dark,
    │   │                            #   no network): skeind-remote-mode.html (remote mode as built),
    │   │                            #   hosts-pairing.html (pairing and connecting as built, #987),
    │   │                            #   daemon-owned-terminal.html, settings-redesign.html (the Settings
    │   │                            #   redesign mockup, epic #1035). The doc they render stays authoritative
    │   ├── structured-harness-recon.md # Recon (#935): ACP as a structured harness front-end per kind,
    │   │                            #   and A2A as an opt-in gateway on skeind. Research; #937 built the claude part (see docs/structured-mode.md)
    │   ├── structured-mode.md       # Structured mode for claude (#937): prerequisites, switching, how it
    │   │                            #   works, the session updates stream (late attach), the
    │   │                            #   `structured` requests, refreshing the pin, limits
    │   ├── grok-build-recon-*.md    # Recon of grok-build: reference designs for the review
    │   │                            #   surface (§3 xai-hunk-tracker) + git writes (§6)
    │   ├── files-pillar-design-brief.md  # Design brief behind #49 / #184 / #185
    │   ├── live-context-*.md        # Live Context specs — authority chain in "Design refs" below
    │   ├── working-prototype-plan.md, chapter-*-plan.md, *-recon.md, epic-50-*
    │   │                            # HISTORICAL records of shipped chapters 1–8 + epic #50.
    │   │                            #   Useful for "why", wrong about "what is"
    │   └── design/                  # Design handoff bundles (read-only reference)
    ├── scripts/local-bundle.sh      # macOS bundled-.app smoke test (NOTE: uses the RELEASE
    │                                #   identifier, unlike tauri:build:local)
    ├── scripts/package-host.sh      # Builds the skeind host tarball (#993); release.yml runs it
    │                                #   for Linux and macOS and signs it with the updater key
    ├── packaging/skeind-host/       # The systemd user unit and launchd plist templates shipped
    │                                #   in that tarball
    ├── .claude/skills/              # git-workflow (branches + commits),
    │                                #   pr-workflow (PRs, stacks, gh traps)
    ├── .githooks/pre-commit         # The de facto gate (CI is manual-trigger only)
    └── .github/workflows/           # ci.yml (workflow_dispatch only), release.yml (tag-driven
                                     #   3-OS matrix + updater latest.json), audit.yml (weekly +
                                     #   dispatch: npm audit + cargo audit on both lockfiles,
                                     #   report-only, #882)

## Data flow

- **Rooms** persist in sqlite at `<APP_DATA>/skein.db`, one row per
  room, the whole Room as a camelCase JSON blob. `useRoomsStore.ts`
  hydrates once on mount (`db_load_rooms`), which also fills the daemon's
  in-memory `RoomStore` (#729), the authoritative copy (the load persists
  anything dirty first, under the store lock, so it cannot overwrite a
  mutation). The webview only reads: every write is a room command
  through `rooms_execute`; the store applies it, writes the
  changed rows only (`Database::write_room_rows`, never a wipe +
  re-insert) and broadcasts `skein://rooms-changed`, which every client
  applies whatever its origin (`roomsProjection.ts`, `roomChanges.ts`,
  `useRoomsProjection.ts`; since #986 per daemon: each has its own
  hydrating flag, queue and seq watermark, events are read by their
  top-level `daemon`, and the client keys rooms and harnesses by
  `RoomKey` / `HarnessKey`, `<daemonId>/<id>`, see `daemonKeys.ts`).
  **Remote host rooms (#989):** the webview loads each connected paired
  host's rooms (`db_load_rooms` with `daemon`) on every new connection
  (`useHostRooms.ts`, `hosts/hostRooms.ts` decides, `hostRoomsRunner.ts`
  runs; a failed load is retried 1, 2, 5 s then every 5 s). While an enabled
  host is not connected (or its rooms are not loaded yet) its rooms are
  stubs from the `skein:hostRooms:<daemonId>` cache (`{id, name,
  repoRoot?}` only, written from live rooms only): dimmed tabs, a host card
  for the harness column, a note for the right pane. A disabled host's
  rooms are hidden, its cache kept. No command is sent and no sign-off,
  status or branch is read for an offline room (`isOfflineRoom`,
  `guardOffline`); the cache never holds a sign-off. A host's failure never
  touches the local load's retry card or #167 state. See
  docs/skeind-p3-design.md, "Slice 14 as built (#989)".
  **New room on a host (#990):** the form's target daemon gets every probe
  (git_inspect_folder, list_harness_agents, git_propose_worktree_path), the
  worktree write (git_add_worktree) and the create; remembered choices are
  per (daemonId, path) (`NewRoomMemory.hosts`). A remote host's proposed
  worktree path must lie under its workspace root, checked lexically in the
  webview. See "Slice 15 as built (#990)".
  **New room with a worktree (#449):** the form only validates (`planRoom`),
  then the dialog closes and a client-only pending room (never sent to the
  daemon, not in the rooms projection, gone if the app closes) runs
  `git_add_worktree` then `CreateRoom`; the finished room takes focus only if
  its placeholder is still on screen (an open Control Center covers it), and
  any result whose placeholder is not on screen sends a notice. While a card covers the
  workspace no harness counts as viewed (badges and toasts still fire). A
  failure stays as a failed placeholder with git's reason and Retry resumes at
  the failed step. The room and harness ids are fixed per job, so a retry
  after a lost reply cannot make a second room (refusal `exists` = created,
  only on a retry of the room step), and a retried worktree step adopts an
  existing worktree only when no room or other pending job uses that folder.
  The client removes nothing from disk; `add_worktree` in skein-git
  rolls back the branch, admin entry and folder it made when the add fails.
  **Design preview of a remote room (#992):** `design_preview_base` returns the app's own loopback forwarder URL, which pulls
  each file with `design.fetch` over the room's connection; see "Slice 17 as built (#992)".
  **Coalesced (#594, now by the daemon, #729):** a
  change to which rooms/harnesses exist or their
  scope (the structural key: ids, names, order, archived/retired, cwd, repo/branch, harness agent/session/remote/frontEnd/shellClaim, attribution)
  is written at once, because Rust reads the persisted rows; anything else is
  debounced 500 ms / max 2 s and flushed on window close, Cmd+Q, updater
  install and page hide (`roomsFlush.ts` calls `rooms_flush`). **#167 hardening:** unparseable rows
  are quarantined to `sessions_quarantine` (never silently dropped);
  a failed load installs no rooms and shows a retry card;
  the store refuses every mutation before a successful load; WAL +
  `skein.db.bak` / `.bak.1` last-known-good snapshots rotate on the
  first clean non-empty load per process. **Daemon-owned fields (#755):**
  `Harness.sessionId` and `opencodeVersion` are written only by the
  daemon, field-level (`RoomStore::edit_harness(es)`); a client write
  to an existing harness cannot change them (`PatchHarness` refuses them,
  `owned_field`); only a new record (`AddHarness`, `CreateRoom`) carries a
  value, and the
  client reports what it observed through `harness_session_report`
  (capture / replace / clear, origin `daemon-session`), seeing the result
  on `rooms-changed`. `Harness.desiredRun` (`running`|`stopped`, absent
  = running) and `restartGen` (absent = 0) are daemon-owned too (#759):
  `PatchHarness` refuses them, and
  both are in the structural key; only `RestartHarness` (bumps
  `restartGen`, clears `launch` and `shellClaim`, sets running) and
  `SetHarnessRun` write them. `Harness.frontEnd` (absent = PTY, #937) is
  daemon-owned the same way: only `SetHarnessFrontEnd` writes it, and it
  is in the structural key. **#842:** `Harness.lastSize` (`{rows, cols}`) is
  daemon-owned (`PatchHarness` refuses it, not in the structural key): the
  runner records the size owner's applied size (`harness_runner/view_size.rs`).
  `Room.gate` (`missingFolder` | `repoMismatch`, absent = not gated),
  `repoIdentity` and `repoRoot` are daemon-owned too: `PatchRoom` refuses
  them (`owned_field`), and a client sets `repoIdentity`/`repoRoot` only in a
  new room's record at `CreateRoom` and in `RepointRoom`'s parameters; the
  daemon writes the rest (`room_gate/`, field-level `RoomStore::edit_room`,
  origin `daemon-gate`). `Harness.launch` and `shellClaim` are
  daemon-owned too (#758, closing #775 gap 2): `PatchHarness` refuses them
  (`owned_field`), and a new harness starts with no claim. They are written
  only by `StartShell` (Enter on an exited pane: `launch` = shell, claim
  cleared, `restartGen` bumped, running), `SetShellClaim` /
  `ReleaseShellClaim` (the #517 follow; the former also writes `sessionId`
  and is refused `not_in_shell` outside shell mode), `RestartHarness`,
  `SetHarnessFrontEnd`, the first-fill normalisation (#785) and
  unarchive. The webview sends `cmd` only inside the new record of
  `AddHarness` / `CreateRoom` (#754; since #758 batch 2 not at unarchive, since
  batch 3 not as a whole record); the spawn still needs it for PTY records. **Per-room revision and
  intent commands (#756):** `Room.revision` is daemon-owned: every write
  path (`execute`, `edit_harness(es)`, `edit_room(s)`) bumps it once per touched
  room, a client value is ignored, and a new room starts at 1. `rooms_execute` /
  `RoomStore::execute` take `RoomCommand`s (rename, archive, add/close
  harness, `RestartHarness`, `SetHarnessRun`, patches, ...);
  `PatchRoom`/`PatchHarness` are refused, never merged, on a stale
  `expectedRevision`; other intents carry none. The
  four agent verbs write through them; the webview's launch and shell-claim
  writes do too (#758 batch 1), and so do the room lifecycle actions (#758
  batch 2: rename, reorder, create, archive/unarchive, delete, restore,
  retire and repoint, with no
  optimistic echo: the state follows `rooms-changed`), and so do the harness
  lifecycle actions (#758 batch 3: add, close, reorder, rename, and the
  `envProfile`/`designEntry`/`designDevice` patches through `PatchHarness`);
  `activeHarnessId`, attention, `pendingNotifications` and todos go through
  commands too (#758 batch 4: `SetActiveHarness`, `PatchHarness` of
  `pendingNotifications`, `PatchRoom` of `attention` and `todos`). Batch 5
  removed the legacy sync (`roomMutations`, `roomsSync`, `roomsRebase`, and
  the app's `rooms_apply` command): the webview's rooms state is a pure
  projection of the `db_load_rooms` snapshot plus the `rooms-changed`
  stream, and only `useRoomsHydrate.ts` and `useRoomsProjection.ts` call
  `setRooms`. #970 then removed the `rooms` request `apply` (with
  `RoomMutation`) and the ensure request's `run_shell` field at
  PROTO_VERSION 12: every write is a room command or a daemon field-level
  edit. See docs/skeind-p2-design.md.
  **Event seq (#757):** `rooms-changed` carries the per-daemon event seq,
  and `db_load_rooms` returns the seq its rooms are valid at; the client
  drops events at or below it (`roomsProjection.ts`). See
  docs/skeind-event-sink.md. **Field policy: every field
  added to Room/Harness after v0.2.5 MUST be `#[serde(default)]` or
  `Option`** — a required field makes old blobs unparseable.
  `repoRoot` (the #76 group key) is set at create and re-derived by the
  daemon's room gate (#842: by the reconcile worker, after every rooms load and
  when a room's folder or archived state changed) — but only when the identity check below says
  the folder is the same repo (or can't tell), so a mismatched room keeps its
  old value — and it is never cleared: a room whose folder later vanishes
  keeps its group (#164). The webview no longer writes it except in
  `RepointRoom` and a new room's record.
  **Retired rooms (#417):** `retired` (epoch ms, only ever on an archived
  room) means history — hidden from Reopen unless "Show retired", never
  matched by open-from-outside (`open_request.rs`), and reported by
  `find_rooms_for_path` with `retired: true` / `safe_to_remove`. It keeps
  its `sessions` row, so the #237 `sweep_orphans` never erases its
  history; only Delete forever does. The `Room` struct (skein-proto
  `rooms.rs`, serialized by skein-daemon's `db`) is what the store
  writes (`save_all` survives for migration and tests only) and it has
  no catch-all, so any new frontend Room
  field must be added there too or it is silently dropped on save.
  **Repo identity (#418):** `Room.repoIdentity` = `{rootCommits, originUrl?}`,
  the root commits from a first-parent walk of HEAD (`originUrl` is display
  only, never compared); stored at creation and backfilled by the daemon for
  every room, archived included, once the folder yields a non-shallow repo
  with a root commit. Since #842 the daemon decides (`room_gate::evaluate_room`,
  disk and git only) and stores the verdict as `Room.gate`: a missing folder
  is `missingFolder`, and `repoMismatch` is the identity check
  (`check_identity`): `unknown` when nothing was stored, the folder is
  missing, or the repo is shallow (`RepoIdentityDto.shallow`), and `mismatch`
  when the folder isn't a repo, is a repo with no commits (an unborn HEAD
  cannot be the recorded history), or the root sets are disjoint. An archived
  room is never gated. A folder is missing only when it is gone or not a directory;
  any other filesystem error is unknown and leaves the stored gate as it is
  (`folder_state`). It runs in the reconcile worker, which re-evaluates the open
  rooms before its start pass and the archived ones after it: every room after
  a rooms load (the load only calls `request_reconcile`), otherwise rooms whose
  folder or archived state changed (create, unarchive, repoint); also when a
  spawn (PTY or structured) is refused for the folder (`note_gate_refusal`),
  and on the `rooms` requests `recheckGate` (the app sends it on active-room
  change) and `confirmSameRepo` ("It's the same repo": stores the folder's
  identity, clears the gate; refused `not_storable` / `folder_missing` /
  `unknown_room`). `start_wanted` skips a gated room and the spawn-time check in
  `SpawnPlan::from_record` stays the enforcement; Rust open-request resolution
  and `find_rooms_for_path` still read the disk themselves. The webview only
  renders: `gatedRooms` (`roomGate.ts`) turns `Room.gate` into the card sets.
  A mismatched room renders `RepoMismatchCard`
  instead of `HarnessColumn` (retire / repoint / "it's the same repo"), is
  skipped by open-from-outside, is flagged `repo_mismatch` by
  `find_rooms_for_path` (`safe_to_remove` unchanged), and is kept out of
  strip grouping (`buildStrip`'s `ungrouped`) so it never joins the repo now
  at its path. Review discovery (#221) is paused while a room is gated, so
  the foreign repo's files are never baselined. Known limits: a shallow
  clone reads as unknown (never stored, never flagged — its first-parent
  root is a graft boundary); a room whose HEAD moves to an orphan branch or
  through a history rewrite can read as a mismatch, which is exactly what
  "It's the same repo" resolves; a room created in a folder that isn't a
  repo yet gets its identity at the next launch.
- **PTYs** live in `PtyManager`, and since #731 the daemon's
  `HarnessRunner` starts and stops them. A view calls
  `harness_ensure_running` (for a structured harness it refuses with code
  `structured`, see Structured mode), which spawns from the stored record (or
  reuses the running process) and returns the spawn result; output
  streams over a per-attach `tauri::ipc::Channel<PtyEvent>` — a tagged
  enum `{kind:"data",chunk}` / `{kind:"exit",code}` — that is one
  viewer's sink (the data are VT-subset frames since #810, not raw
  bytes). Unmounting a view calls `harness_detach` with its attach id and
  never kills; the other viewers stay attached. A view that re-attaches
  without detaching (a webview reload) replaces its connection's earlier
  viewer of that harness (#886). The reloaded page's boot call also
  closes every stream the old page opened (#902). A harness stops when its record is
  removed, its room is archived, or its `desiredRun` is stopped (or
  `harness_stop`). With no
  view attached the PTY's one engine still parses the output, keeps the
  screen and answers device queries (ConPTY's startup cursor query too);
  an attach starts with a `grid` event and a full redraw frame (no
  repaint resize), and the view follows `grid` and only proposes sizes
  (docs/skeind-terminal-design.md, "T-4 as built", "T-6 as built").
  PTYs survive room/harness tab switches: all active rooms and all their
  harnesses stay mounted, hidden with `display:none`. PTYs die with skeind, not the app: quitting the app leaves skeind and its PTYs running unless the `stopDaemonOnQuit` pref (default off) is on. Stopping a harness ends its whole
  process tree, not just the child (#190); the limits are in `pty/tree.rs`. Since #752
  the spawn derives its argv from the record at spawn time
  (`harness_argv/spawn.rs`): `--resume`/`--session` only when a probe run
  then finds the session (for opencode the probe reads both `session`, v1,
  and `session_v2`, v2; `prepare_opencode_spawn` then checks the table of
  the version that actually runs, and when the stored id belongs to the
  other major version it starts a fresh session and reports `sessionNotice`
  in the spawn result, #679), never `--continue`, and the shell argv when
  `Harness.launch` is a shell (Enter on an exited pane sends `StartShell`, which
  sets it and leaves `cmd` alone; Restart harness clears it, and since #768
  is allowed on an exited harness; the daemon's first fill returns a tool
  harness left in a shell to its tool, #745, #785, and so does unarchive,
  #758).
  There is no boot preparation pass (#785 removed `boot_resume.rs`, its
  barrier, plan and the `daemon-boot` origin). `RoomStore::load_with` runs
  `normalize_loaded` (`room_store/normalize.rs`) on the process's first
  successful fill only, under the store lock, before the rooms are
  installed: a Claude/opencode/Hermes harness in shell mode (explicit
  `launch`, or the pre-#752 shell argv in `cmd`) goes back to its tool
  (`cmd` = the program, `launch` and `shellClaim` cleared, `sessionId`
  kept), a shell claim on a record not in shell mode is cleared, and
  `--port`, `--hostname` and `--continue` are stripped from a legacy
  opencode cmd (#754). All rooms, archived too; changed rooms are written
  at once, a failed write is logged and retried by the debounced write.
  No event, no revision bump, no session probe: the spawn probes the kept
  session id. Later loads never normalise, so a shell from `StartShell`
  survives a reload. `RoomsLoader` (`rooms_load.rs`) wraps the load and
  pokes the reconcile worker after every successful one, with zero rooms
  too. The opencode port is picked at spawn (`SpawnPlan::from_record`,
  `PortPicker`) and reported in the spawn result
  (`PtySpawnResult.opencodePort`, kept in the runner's running entry);
  a failed pick spawns without `--port`. A stored opencode cmd is
  `opencode` plus `--session`/`--agent`. Stale session ids are the
  spawn's business (it probes and writes the id back, a field-level edit
  since #755). Since #759 the reconcile is two-way
  (`harness_runner/desired.rs`): at daemon start (no client needed,
  `Daemon::start_rooms`) and after later loads the daemon starts each open
  room's harnesses whose record wants them running, at the harness's
  `lastSize` (else 24x80) until a view attaches, and restarts one whose `restartGen` or launch mode changed
  (Restart harness is the `RestartHarness` intent). Each new PTY process
  emits `skein://harness-started` (#842, with `seq`; `{roomId, harnessId,
  start: fresh|resumed|shell, initiator: view|reconcile|agent, sessionId,
  sessionDropped}`), `resumed` only when the argv resumes; no attach, refused
  spawn or structured start emits it, and nothing consumes it yet. See
  docs/skeind-p2-design.md, "Desired run state and two-way reconcile
  (#759)". The frontend takes the port from the ensure result
  (`EnsureResult.opencodePort`). Reopening an archived room sends `UnarchiveRoom`
  (#758 batch 2); the spawn derives the argv, so there is no client resume
  rewrite (the Tauri command `rooms_resume_cmds` is gone; the daemon request stays). See docs/skeind-p2-design.md, "Slice 3" and "Opencode port at spawn (#754)".
- **Watchers** (`WatcherManager`, notify-debouncer-mini, 200 ms,
  `.git/` deliberately unfiltered) push `()` over a Channel; the
  active room's Live Context re-fetches `git_diff` and the status-bar
  branch on each tick.
- **Harness telemetry** (epic #50 + issue #80): Claude Code — Skein
  pre-allocates the session uuid (`--session-id`; PTY mode, in structured
  mode the adapter chooses the id, see Structured mode), tails
  `~/.claude/projects/<encoded-cwd>/<sid>.jsonl` (50 ms debounce);
  opencode — Skein pins `--port` and subscribes to the embedded
  server's `/event` SSE stream. **Since #732 the machine, the #277/#446
  deferral, the subagent and background-task registries, the watchdogs
  and the supervisor live in `crates/skein-daemon/src/harness_phase/`
  (`PhaseService`, driven since #761 by `skein-phase-deadline`, which
  sleeps until `PhaseMachine::next_deadline` and ticks then, and by
  `skein-phase-supervisor`, every 5 s; no 1 s tick); the webview runs none
  of it.
  The frontend names in the paragraphs below (`deferral.ts`, `tickWork`,
  `harnessActivityCore.ts`, `harnessActivity.clearPermission`, the
  `subagents.ts`/`backgroundTasks.ts` "registries", "the frontend
  tick") are the rules' old homes: read them as the Rust modules of the
  same name (`deferral.rs`, `work.rs`, `permission.rs`, ...) or, for
  reads and subscriptions, the mirror (`phaseMirror.ts`).** The daemon
  publishes a `PhaseUpdate` per changed harness on
  `skein://harness-phase` (`stream.rs`; its `seq` is the per-daemon
  event seq, stamped under the service lock, docs/skeind-event-sink.md;
  its `view: PhaseView` is the
  wire type, never the machine's `HarnessActivity`: the nine display
  and notification fields only; the daemon's `prompt_delivery/` decides
  every send and the webview asks it through `harness_gate_check`;
  `PhaseView` lives in the daemon crate until the transport work
  moves the phase wire types to `skein-proto`; the `skein-phase-out` thread
  writes the `harness_events` rows first, so the app writes none) and
  the webview mirrors it (since #986 per `HarnessKey`, with a seq per daemon;
  an update with no `daemon` is dropped); badges, toasts and OS notifications stay in
  the frontend, driven by the mirrored transitions. The inputs only a
  client can see (keystroke, induced-output mute, launch signal,
  session switch, startFailed, restartRequested; six inputs since #810,
  which moved the Hermes screen reading and its launch stand-in into the
  daemon; the daemon records its own prompt submits) go back through
  `harness_phase_input`. Since #983 the induced-output mute is kept per
  client connection: output is muted while any client's 800 ms window is
  live, and a connection's windows are dropped when it closes
  (`drop_client`, `DaemonLink::client_closed`). A keystroke from any
  client counts as user input. Each source feeds two consumers:
  (a) semantic events → the daemon's phase sinks (the adapter's own, and
  the webview's teed channel, which `harnessEvents.ts` keeps for the
  non-phase effects: Claude `cli_version`, opencode session capture and
  agent label) → `PhaseService` (transitions drive the mirror, and so
  badges/toasts/OS notifications), and
  (b) action extraction → `harness_actions` rows in sqlite + a global
  `"harness-action"` Tauri event for live rows only. **Where the store
  paths and row shapes live: `crates/skein-harness` (#209)** — parser
  fixes go there, not in the adapters, so the app and any standalone
  cost tooling stay in sync.
  **Subagent awareness (#276, epic #298):** the main transcript never
  carries a subagent's own rows — zero sidechain rows in every session
  sampled; the two `isSidechain` filters in
  `claude.rs`/`harness_events_claude.rs` are defensive legacy, not
  load-bearing. Each delegation gets its own sibling file,
  `<sid>/subagents/agent-<id>.jsonl`, with an undocumented
  `agent-<id>.meta.json` sidecar giving `agentType`/`description`
  (`crates/skein-harness`: every field optional, unknown keys ignored on
  purpose — the shape belongs to Claude Code, not Skein).
  `harness_events_claude.rs` (in skein-daemon) tails every such file on the same debouncer
  as the main one and re-derives the live set from the transcripts on
  every attach, never from a `SubagentStart`/`SubagentStop` hook pair —
  #276 shipped without the hooks it originally specified, because a
  hook-fed set of outstanding ids can drift from reality with nothing to
  repair it (parked in #309, which also records that upstream
  `SubagentStop` is reported not to always fire). A subagent has no user
  to await, so its own end of turn IS its exit: a terminal `stop_reason`
  (`end_turn`/`stop_sequence`/`max_tokens`) means done, verified 221/221
  on real transcripts — nothing polls mtime. Since Claude Code 2.1.285 a
  subagent usually ends on its `SubagentHandback` tool's `tool_result`
  (flagged `toolEndsTurn`), with no terminal assistant row after it, so
  that result is an exit too (#440; 283 such endings in 3,643
  transcripts, all 2.1.285; 2.1.271–2.1.284 also call `SubagentHandback`
  but follow its result with a terminal `end_turn`, which the state
  machine counts once). The exit is the result, not the `tool_use`,
  because the report is delivered only then. The per-subagent state
  machine lives in `crates/skein-harness` (`SubagentLifecycle`), shared
  by the live tail and the attach scan, and only a new user prompt row
  re-opens a finished subagent (assistant or `attachment` rows after an
  exit no longer do, nor does a `queueTranscriptOnly` row; `isMeta`
  rows still do, since 1525 of 1526 post-exit ones were followed by
  assistant work). The frontend mirrors the
  live set in a pure per-harness registry, `subagents.ts`. The feed
  already renders the delegation via the main transcript's `Agent`
  tool_call row, so the only new row is `subagent_end`: a *background*
  subagent's `AgentRow` lands at launch and nothing else ever marks it
  finished.
  A local slash command (`/context`, `/model`, …) is not a turn
  (#463): its `system`/`local_command` rows and the `isMeta` user row
  carrying its output start nothing, so the harness stays `waiting`
  and its mail keeps flowing; `LocalCommandTracker` in
  `crates/skein-harness` decides it by position, because peer and
  subagent hand-back messages are `isMeta` too and do start turns.
  Since #831, Claude Code 2.1.312–2.1.333 records `/login`, `/mcp` and
  `/exit` as plain user rows only (an `isMeta` `<local-command-caveat>`
  row, a `<command-name>` invocation row, a `<local-command-stdout>` row)
  with no `system`/`local_command` row; the tracker treats the invocation
  as output by its position right after the caveat, unless its
  `origin.kind` is `"human"`, and a `<command-name>` row with no caveat
  before it still starts a turn.
  **End-of-turn deferral (#277, epic #298):** a main session ending its
  turn while `subagents.workingCount` is non-zero does not move to
  `waiting` — that phase means "your turn", and it was a lie while
  delegated work ran, measured on 127 real session dirs: 1,894
  end-of-turns with a subagent still running, in 119 of them (94%).
  `awaitingPromptFromAdapter` arms a deferral instead of moving the
  phase; no new phase was added (decision (c) on #277) — the harness
  stays `running` (or `permission`, which outranks it), and
  `statusLabel` prints "delegating · N agents" in its place. The
  dominant resolution needs no timer: any main-transcript work signal
  disarms the deferral, and the session's OWN next end-of-turn — by
  when the working set is empty, since it woke to work the delegation's
  result — is what actually flips to `waiting`, carrying
  `delegationSummary`'s "N delegated agents finished". Measured on 1009
  real delegations, that wake-up followed a subagent's terminal row
  every time: 27 ms median, 1.7 s p90, 54.1 s max. Two safety nets exist
  because a leaked entry means permanent silence, worse than the noise
  being fixed: `DELEGATION_SETTLE_MS` (60 s, above the 54.1 s worst
  wake-up) flushes once the working set is seen empty and stays empty;
  `DELEGATION_CEILING_MS` (15 min of total subagent silence — measured
  2.4% of 1038 real subagents have an internal quiet gap that long)
  presumes the working set gone and notifies without claiming anything
  finished, since Skein can't know that. The ceiling was being left
  unarmed before #440: a `queueTranscriptOnly` user row (a
  `<task-notification>` Claude Code writes after an end of turn, which
  starts no turn — 0 of 55 did) used to read as a work signal and
  disarm the deferral, and it no longer does. The restart leak — every
  attach-time subagent reading as newly working — is closed by
  `ClaudeEvent::SubagentStart.initial`, true only for the disk-seeded
  attach batch; `subagents.workingCount` excludes those via
  `SubagentEntry.fromAttach` (sticky false once a live start is seen;
  2.8% of real transcripts are these orphans). The mechanism keys only
  on outstanding-work counts (below), not on anything Claude-specific — the
  sources are `delegation-settled`/`delegation-ceiling`, not
  `l2c1-claude-*` — so a future opencode child-session signal would
  inherit it for free; opencode registers no subagents today, so the
  count is always 0, and none of this needs #215 config injection, same
  as subagent discovery generally — only the *permission* signal does.
  **Background tasks feed the same deferral (#446/#441):** it keys on
  `outstandingWork` in `deferral.ts` = `subagents.workingCount` +
  `backgroundTasks.workingCount` — one deferral, one set of timers, still
  no new phase; the tick rules moved there from `harnessActivityCore.ts`
  (`tick_work`). The registry is the daemon's `background_tasks.rs`
  (mirroring `subagents.rs`); `backgroundTasks.ts` only serves its live
  list from the mirror: attach-seeded tasks (`initial = true`) are
  `fromAttach` and never count, since a missing `.output` trailer does not
  mean running, and an `overdue` flag keeps a task listed after a ceiling
  released it but stops it counting, so it cannot re-defer the next turn.
  Ceilings are per kind and driven by the daemon's deadline driver (#761;
  the adapter's own deadline sweep only runs on transcript ticks): a Monitor with a timeout ends at
  startedAt + timeout (`expireDue`) and the ordinary settle rule follows;
  Bash/PowerShell and persistent or timeout-less Monitors get
  `BACKGROUND_TASK_CEILING_MS` (15 min, from the later of deferral armed
  and task started) and are then marked overdue. The subagent ceiling is
  unchanged. When everything outstanding is ended or released and at least
  one was released, the deferral flushes at once to `waiting` with source
  `delegation-ceiling`, and the notification says "N background tasks still
  running" (`stillRunningSummary`), never "finished". 15 min because
  Bash-woken wake-ups measured median 215 s / p90 ~20 min, 28% of affected
  end-of-turns were woken by the human first, and some tasks never end:
  silence costs more than an early notice — tune from `harness_events`
  `delegation-ceiling` rows. #441's watchdog (`tickStaleWork`): phase
  `running`, authoritative, no deferral armed, outstanding work > 0 and no
  main-transcript turn signal, subagent activity or new task start for
  `DELEGATION_CEILING_MS` presumes subagents gone and tasks overdue and
  flips to `waiting` with source `work-watchdog`, claiming nothing
  finished; it is what catches an unrecognised row shape disarming a
  deferral, as #440's queue-only rows once did. Held mail and nudges (#381)
  go out on either release through the ordinary transition-to-waiting
  trigger, which the daemon's delivery worker hears through the phase
  listener (#733). The supervisor's `ended_turn_not_waiting` and
  `deferral_without_work` now guard on subagents plus background tasks
  (`backgroundWorking` in its snapshot), and its `mail_held` invariant
  gets facts since #733 part B (the worker's last nudge and refusal, plus
  a fresh unread count for a `waiting` harness).
  **Background tasks (#444/#445, epic #439):** a `Bash`/`PowerShell`
  `run_in_background` command, an auto-backgrounded one, or a `Monitor`
  is a *task*, not a subagent. The pure parsers and a per-session state
  machine live in `crates/skein-harness` (`claude::background`,
  `BackgroundTasks`); the adapter feeds it every row of the main file
  and of every subagent file. Live = starts, minus terminal
  `<task-notification>`s (from any carrier: a `queue-operation`
  enqueue, the user-row delivery or a `queued_command` attachment,
  deduped per id), minus `TaskStop` results (which write no
  notification), minus Monitors past their deadline. The Monitor expiry
  has no status tag and is recognised only by its event text, pinned in
  fixtures; an unrecognised status reads as ended. It is
  order-independent, because a subagent's start lands in its own file
  while its terminal enqueue lands in the main file. Events are
  `ClaudeEvent::BackgroundStart { initial }` / `BackgroundEnd`, plus
  one `background_end` harness_actions row per real terminal; a task
  whose owning subagent exits ends as `subagent_ended`, with an event
  but no row. Attach re-derives with `initial = true`, like
  `SubagentStart`, and trusts the `.output` trailer (`[exited with code
  N]` / `[killed]`) only when present: a hard-killed `claude` writes
  none and its child keeps running (verified 2026-09-30). Every end,
  event or row, is gated on an announced start: the adapter promises
  each announced start exactly one end and says nothing about a task
  it never announced. A task-notification user row is
  `UserPrompt { task_notification: true }`: it still moves the phase
  to running, but it is not a human submit. The frontend consumer is
  `backgroundTasks.ts` (#446, above); its display wording is still #447.
  Design and evidence: `docs/background-task-recon.md`.
  **`permission` is its own phase (#86)**, distinct from `waiting`
  (end of turn / needs input), and outranks it everywhere. Claude's
  JSONL records nothing when a dialog opens, so the signal is a
  `PermissionRequest` command hook in the #215 plugin bundle that
  curls `POST /api/harness/permission`, which the daemon's route feeds
  straight into `PhaseService` (gated from the stored record: in
  post-exit-shell mode only a matching shell claim accepts it; the
  `skein://harness-permission` event is still emitted but the webview
  no longer listens) (verified: it does not fire for auto-approved
  tools). Nothing says
  when the dialog is *answered*, so a decisive keystroke in that PTY
  clears it, backed by the next tool_result / prompt / end-turn;
  PTY output and "still working" adapter events never do. opencode
  gets exact `permission.asked`/`replied` ids; its `question.*`
  events map to `waiting`. Injection off = no Claude permission
  signal, just `waiting` as before.
  A subagent's own `PermissionRequest` fires the same hook — POSTing to
  `/api/harness/permission` exactly like a main-session dialog — but the
  *answering* tool result lands only in the subagent's own transcript,
  which nothing in the main tail reads, so the keystroke fallback can't
  clear it either, and a mouse click reaches it even less (a click
  arrives via xterm's `onData`, not `onKey`, so it was never going to be
  seen). That was epic #298's headline bug: the badge stuck for minutes
  on a subagent dialog nobody could answer with a keystroke. The fix is
  the subagent's own answering tool result: `SubagentToolResult` calls
  the machine's `clear_permission`, a no-op unless the phase is already
  `permission`, moving it only to `running` — never
  `waiting`/`idle`/`spawning`/`exited`, and never a notification,
  because a subagent tool result proves only that its own gate is gone,
  not that the harness is doing anything in particular.
  That "own gate" claim needed enforcing, and review caught that it
  wasn't: the hook payload carries `agent_id` when it fires inside a
  subagent, Skein reads it (`agent_api/http/hooks.rs` in skein-daemon), hands it
  to `PhaseService`, and stores it as `permission_agent_id`;
  `clear_permission(id, source, agent_id)` now clears
  only when the stored `permissionAgentId` is `null` **or** equals the
  reporting subagent's id. The null case still clears unconditionally —
  that is a main-session dialog, or a CLI that didn't report the id, and
  falling back to the old behaviour is the safe direction, since a
  dialog cleared slightly early is recoverable while one stuck for
  minutes is the bug being fixed. The bug this correlation prevents,
  worth naming because it is non-obvious: two background subagents, B
  opens a dialog, A returns an unrelated tool result, and without
  correlation A's result clears B's still-open dialog — the badge reads
  "running" while the harness is actually blocked. Concurrent delegation
  is exactly this epic's target workload. A user action (the decisive
  keystroke) and adapter loss (`releasePermission`) still clear
  unconditionally, whoever opened the dialog.
  `/api/harness/permission` now writes one `tracing::info!` per request
  (#176) — the 2026-09-19 incident could only be reconstructed from the
  database because it did not.
  The Live Context store backfills the newest 500 rows per room and
  appends live ones; the Plan and Activity cards both render from that
  one array. It is **room**-scoped, so the Plan card shows every
  harness's todos in one list — a known and accepted consequence.
- **Claude usage history (#341, #343):** cost data is one `api_usage` row per
  API response (unique per harness and `message.id`); `turn_cost` is only the
  end-of-turn marker. `usage_rebuild/` fills in what the live tail did not
  write, once per database (marker `usage_rebuild_state`, started only by
  skeind's `run.rs`; `UsageRebuild::run` can be called again). It covers every
  stored room, archived too, and harnesses closed out of their room. A
  transcript belongs to the harness whose record names the session or whose
  stored `turn_cost`/`tool_call` `source` is one of its assistant row uuids
  (that is how earlier sessions are found; no session id is stored in the
  rows). Each response goes to the owner that started last before it, where a
  start is the later of the first action and the first phase event, so turns
  from before the harness are skipped. The last response of a file written in
  the last 10 minutes is left to the live tail; a pass that left any runs once
  more 11 minutes later before the marker is set. `usage_rebuild_harness` holds
  each harness's outcome; `incomplete` (`usage_history_incomplete_count`), not
  `status`, is what a report counts, because Claude Code deletes old
  transcripts. opencode is not rebuilt: its `turn_cost` rows are per step.
  **The last response (#1116):** a response is closed by the row after it, so
  the last one of a session or subagent is written only once its file has been
  quiet for 10 minutes (`transcript::SETTLED_MS`), because a partial row would
  block the final one through the unique index. While attached the tail's own
  fold is closed; a detach stores a `usage_close_pending` to-do instead, which
  survives a daemon stop and credits nothing written after the detach. An
  attach also records the closed responses already in each subagent file.
  **opencode v1 cost rows (#1117):** a live `step-finish` row carries the
  event's time and the part id as `source`; backfill skips a step by that id
  (or, for older rows without one, by content), never by the timestamp
  watermark. `usage_rebuild/opencode_costs.rs` dates the old rows once from
  opencode's own store and fills in their missing `source`, `model`, `provider`
  and `session_id`. A row it cannot match keeps `timestamp_ms` 0, and two rows
  of one step share a `source`, so a report counts each `source` once.
- **Telemetry roll-up (#344):** `UsageReader::telemetry_rollup`
  (`db/telemetry/`, over `telemetry.rollup`) is the one aggregation every cost
  surface must call; there is no second one in TypeScript. An `api_usage` row
  gives tokens, cost and calls; a Claude `turn_cost` row gives turns only, by
  `request_id`; an opencode or Hermes `turn_cost` row gives the cost the tool
  reported, never re-priced. Each `source` counts once within the asked scope,
  before the window applies (Hermes rows share one constant source, so each
  counts). Undated rows count only in the `all` window and are otherwise
  reported in `undated`. `unpricedCalls` says how many calls have no known
  cost. Days are the daemon host's local calendar days, so a remote daemon
  answers in its own time zone. `incompleteHarnesses` is absent until the #343
  pass has completed. The `upstream` check covers all sessions of a harness and
  ignores the window. It runs on its own read-only connection. No index was
  added: on a real 734k-row table, all rooms took about 0.15 s for today and
  1.5 s for all time, warm.
- **Review baselines** (#211, epic #52 D3/D4): a `review_baselines`
  row per (room, file) holds the content the user last reviewed. It is
  captured from the git HEAD blob at the moment a **live** `patch` row
  is recorded — backfill deliberately does not capture, because
  replaying history is exactly when HEAD has already moved past the
  edit. The review pane's **pending** scope renders `baseline →
  worktree`, so a file clears when it is reviewed and *not* when the
  agent commits. Accept advances the baseline and writes nothing;
  reject writes the file back and moves nothing. A file the harness
  only *created* untracked reads as fully added on first touch —
  over-reporting is the safe direction, and one accept settles it.
  (#221: a per-room filesystem watcher also discovers baselines, so a
  shell write, a hand edit or the `files` harness shows up too, not
  only a harness `patch` row — captured with an empty `harness_id`, so
  no chip, until a later `patch` row claims the file. The watcher also
  runs one `git status` catch-up on start, to cover changes made while
  Skein itself was closed; a non-git room has no status to catch up
  from, so it only ever discovers from live watcher ticks. A default set of
  build-output dirs (`target`, `node_modules`, …) and a per-batch cap on new
  baselines live in `crates/skein-daemon/src/review/discovery.rs`, #658.)
- **The review surface** (#212, epic #52 D1/D5/D6/D7): the right pane's
  second tab. Three scopes over one renderer — **branch**
  (`merge-base(HEAD, base) → working tree`, the default and the only
  view that counts committed and uncommitted work together),
  **commit** (one commit vs its first parent), **pending** (the
  baseline model above, and the only scope with accept/reject). Base
  ref is guessed per repo and overridden per room in
  `review_settings`. Comments live in `review_threads` +
  `review_comments`, carry an `author` from the first migration (D7)
  so #213's agent replies are a row change and not a migration, and
  **anchor on the text they were written against, never on a line
  number**. Every thread re-anchors on file open and the new position
  is written back; one that cannot be placed renders above the diff
  against its original code. **Never silently moved, never silently
  dropped** — that is the whole contract, and the matcher lives in
  `crates/skein-review/src/anchor.rs` where it is testable without a
  repo. `review_viewed` stores the *content hash* the user looked at,
  which is what makes "changed since I last looked" fall out for free.
- **The agent API** (#213, epic #52 D8): an axum server bound to
  `127.0.0.1:0` in skeind, serving `/mcp` (MCP streamable HTTP —
  what the harnesses talk to) and a plain-JSON `/api/*` mirror of the
  same verbs. The spawn (`ensure_running`, #731) mints (or reuses) the room's bearer token and
  puts `SKEIN_REVIEW_URL` / `SKEIN_REVIEW_TOKEN` / `SKEIN_ROOM_ID` /
  `SKEIN_HARNESS_ID` into every harness's environment; both harnesses
  expand `${VAR}` in their MCP config, so the ephemeral port never has
  to be agreed in advance. **The token is the scope** — no request names
  a room — and `X-Skein-Harness` is attribution only, never authority.
  Tokens are revoked wholesale on every skeind start: PTYs die with skeind, so
  a token that leaked into an old log stops working. Since #734 a
  room's token is also revoked when the room is archived or removed
  (a `RoomStore` observer, `agent_api/token_lifecycle.rs`); a reopened
  room mints a fresh one at its next spawn, and the old one reads 403,
  not 410. The agent gets
  read, `reply` and `mark_addressed`; **`resolve` is refused by name**,
  because an agent that can close its own comments removes the loop's
  only gate. Writes emit `skein://review-changed` — a comment touches
  only sqlite, so no watcher would otherwise fire. Verbs reuse
  `review_surface::query::file_impl` rather than re-anchoring
  themselves. **A per-harness mailbox** (#327, epic #275) rides the same
  server: a `harness_messages` table, and two verbs, `send_message`
  (`{to, body}`) and `read_messages` (unread first, oldest first, marks
  read). `to` is a harness id or a room id; a room id resolves *at send
  time* to that room's lead harness — the first harness in room order
  that can read mail — so the stored row names someone concrete.
  Messaging is the `mail` tool group, switched in Settings
  (`toolGroups` in `settings.json`, default on) plus per-token
  rate and per-receiver unread caps. Delivering mail into a waiting
  harness — the nudge (#329) — is the daemon's: storing a message calls
  the `set_mail_hook` hook, and the `skein-delivery` worker
  (`prompt_delivery/`, #733) gates and pastes it. This issue's part is
  the queue and its verbs. **`create_room`** (#330) is the one verb
  that opens a whole new room and spawns a real harness in it, in the
  background (`activate: false`, so it never takes over the user's
  screen) — since #734 the daemon does it itself over the `RoomStore`
  as commands (#756, origin `daemon-agent`) and the `HarnessRunner`, with no webview
  round trip: it resolves `(kind, agent)` (claude and the daemon's
  per-kind default agent unless given; the per-folder memory and the
  branch template in webview localStorage are not used) so a `prompt`
  that could never be delivered refuses before anything exists, then
  emits the one-way `skein://agent-room-created` for the toast. With no
  client attached (in the app: no webview window) the daemon spawns the
  harness; with one, its view does. `request_frontend` (the `ClientRequests` seam since #582) now
  carries only the design verbs (`design.*`, which refuse `no_client`
  without a client) and `files.dirty`, the question
  `close_room`/`close_harness` put to a client about unsaved Files
  buffers. The new `Room` carries `createdBy`, naming the calling room
  and harness. It is guarded harder than any other verb —
  the `rooms` tool group switch in Settings (default on), a
  per-room rate cap, an open-room ceiling. Since #411 it is no longer
  alone: `close_room` can archive a room back closed, but only the room
  named in the target's `createdBy` may call it, never itself, and only
  once that room's own sign-off is approved for its current HEAD —
  archiving stays reversible (worktree, branch and record all survive;
  Reopen restores it), which is why this exception exists where
  deletion still doesn't. `open_harness`/`close_harness` extend the
  same *whose decision* line to individual harnesses, in the same
  `rooms` group and behind their own rate cap. `archive_room`
  is still refused **by name**, now pointing at `close_room` instead of
  at "no"; `remove_worktree` and `delete_room` stay refused by name
  outright, because destroying — unlike archiving — stays the user's
  decision (D9, as corrected). The design-pane verbs (#512, #552) ride
  the same server and drive only the caller's own room's design
  harnesses. `context_status` (#689, Directory group) reports the
  calling harness's own context size and the limit that applies to its
  agent (per-agent `contextLimits` patterns, else the default), and sends
  nothing. `list_rooms`, `get_room`, `list_harnesses` and `create_room`
  return a clickable `url` per room and harness (`agent_api/links.rs`, #812), in the build's own
  deep-link scheme (with `?daemon=<daemonId>` since #986, then `&harness=`);
  absent when skeind was given none (`--link-scheme` / `SKEIND_LINK_SCHEME`,
  #1093). Full contract:
  `docs/agent-api.md`.
- **Harness config injection** (#215, epic #52 E): the variables above
  are useless until the CLI knows there is a server at that address, so
  the spawn (`ensure_running`, #731) also appends `--plugin-dir <resources>/harness-config/`
  `claude-plugin` for Claude Code and sets `OPENCODE_CONFIG` for
  opencode. A v2 spawn (the serve sidecar and its `--server` TUI) gets
  `opencode.v2.json` instead: its only differences are the v2-native
  `mcp.servers` shape and `codemode: false`, because v2 otherwise hides
  MCP tools behind its single `execute` tool (#695). Both are **session-scoped and additive** — installed plugins
  and the user's own config still load, and a repo's `opencode.json`
  still beats Skein's — and **nothing is written into the worktree**, so
  there is no file in the review's own diff, no MCP trust prompt, and
  nothing left pointing at a dead port once a room is archived. The
  spawn path passes the harness *kind*, not a guess from `cmd`: the two
  disagree the moment "press Enter for shell" switches to a shell (a
  `launch` mode since #752, formerly a rewritten argv), and
  `--plugin-dir` on a shell would break the spawn. Settings → Environment
  shows what is injected and switches either off; turning
  the opencode one off is how `OPENCODE_CONFIG` becomes the user's
  again, which is why that key is reserved only *while* being injected.
  **Opencode restarted from the post-exit shell (#517)**: that shell now
  gets `OPENCODE_CONFIG` too, and while the pane is in post-exit-shell
  mode `pty/procscan.rs` (in skein-daemon) scans that PTY's own process descendants (never
  a pane sharing the cwd) on output ticks; `opencodeShellFollow.ts`
  acts on what it finds. `--session <id>` re-binds `Harness.sessionId`;
  `--port <p>`, once that process is confirmed listening, re-points the
  live SSE adapter. opencode's TUI binds no port without `--port`, so a
  bare `opencode` or `--session` alone has no event source: the session
  follows when given, the status is not live until Restart harness
  (#490), and a one-time hint in the pane says so. A proven re-bind is
  persisted as `Harness.shellClaim` (#520's field; `opencodeShellClaim.ts`)
  through `SetShellClaim`, released through `ReleaseShellClaim` (#758),
  so a restart resumes `opencode --session <sid>` on a freshly allocated
  port — the claimed port is recorded, never reused — and two empty scans
  in a row (the user quit opencode) release it, restoring the shell.
- **The sign-off** (#214, epic #52 D9 as corrected): a `review_signoff`
  row per room — the reviewer's approval, and **the only thing in Skein
  an agent treats as permission**. The whole design is the `head_sha`
  column: an approval names the commit it was granted against, so a
  later commit makes it read **stale** rather than silently stretching
  over code nobody reviewed. Same trick `review_viewed` plays one level
  down with its content hash. Unresolved threads never block a
  sign-off; the counts ride along so the reviewer decides in view of
  them. The agent reads it through `review_status` and **cannot grant
  one** — `approve`/`sign_off`/`mark_approved` are refused by name
  beside `resolve`, for the same reason.
  **Skein performs no git mutations.** It does not merge, push, or open
  pull requests: which strategy, which forge, what a PR body looks like
  are all things the repo already states in `.claude/skills/` and
  `CLAUDE.md`, and the agent reads them. Skein owns the one fact that
  lives nowhere else. (#229 tried the other way and was reverted; see
  the Roadmap note.)
- **Agent selection** (#246 + #247, epic #219): both CLIs bind
  `--agent` at launch and Claude cannot change it afterwards, so the
  choice is made *before* the process starts — a second step in the `+
  harness` picker, and a field in New room remembered per folder.
  `Harness.agent` is the authority, not the argv: the daemon's
  `cmd_for_kind` and `resume_harness` both re-pass it, because `claude --resume` with no flag
  restores whatever agent the *conversation* started as. Every call
  site gates on `capabilities.agents`, never on a kind comparison.
  Two failures the UI has to name because nothing else will: an
  agent whose `tools` allowlist omits MCP **cannot see the review
  tools at all** — healthy connection, no error, nothing in any log
  (#215) — so those rows are badged; and a stored name that no longer
  resolves is **re-checked at every spawn**, since only a fresh
  `claude --agent X` fails loudly while resume and both opencode paths
  fall back silently. A degraded list never blocks a spawn: it cannot
  prove a name is gone.
  **#248** adds a per-kind default in Settings (`defaultAgents` in the
  daemon's `settings.json` since #730, `SpawnSettings.default_agents`;
  `None` = never imported, and the legacy localStorage map in `prefs.ts`
  is imported once, non-overwriting, via `default_agents_import`; a
  whole-settings save never changes it, only the import and
  `default_agent_set` write it, and both refuse while `settings.json` is
  unreadable),
  preselected in the picker and prefilled in New room, where a folder's
  own remembered agent still wins. No default is an absent key, never a
  name. The agent shows in the status bar and the harness-tab popover,
  worded by `harnessAgent.ts`: Claude is "agent X"; opencode can switch
  mid-session, so it is "started as X" until an SSE `message.updated`
  for a **user** message in the harness's **own** session says "last
  message to Y" (assistant messages report `compaction`; `/event` also
  carries subagent child sessions). The observation is never written
  back to `Harness.agent`, which is what resume re-passes. A structured
  Claude harness passes it through the adapter option instead of
  `--agent` and verifies it (see Structured mode).
  **The model label (#342)** beside it reads "<short name> · last turn",
  an observation that is never written back to the record;
  `Harness.model` is a placeholder, not its source. The daemon reads it
  from `turn_cost` rows: for Claude the newest one naming a model, skipping
  `<synthetic>` (main transcript only); for opencode the newest one of the
  harness's current session, with no label if that row names no model.
  opencode rows carry `model`/`provider`/`session_id`
  since #342; older rows name no model. It travels as optional
  `model`/`modelShort` on the `db_harness_context_sizes` reply (no
  PROTO_VERSION change), so a harness with no context size has no label.
- **Files** (#185): `FileTree` lists via `list_dir`, `FilesBody` reads
  via `read_file_text` and saves via `write_file_text`, which
  round-trips an mtime token to detect a stale write. Buffer text
  lives **only in memory** until saved, so every destroy path — close
  harness, close room, close window — must consult `filesRegistry`
  and prompt.
- **Opening from outside** (#255): `skein .`, a
  `skein://open?path=<abs>` link, or a second launch with a path all
  land in `open_request.rs`'s latest-wins slot; the window is raised
  and the frontend gets a payload-less `skein://open-request` poke,
  then takes the slot through `open_request_take` — on the poke once
  rooms have loaded, and once after hydrate, so a cold launch's path
  waits for the rooms it is matched against (the #294 notification-
  click shape). Resolution runs at take time over the stored rooms,
  canonicalizing both sides: deepest owning folder wins, an open room
  beats an archived one, a room *under* the path never counts. The
  frontend keeps you in the room you are in if it is one of the equal
  owners, otherwise focuses/reopens via `unarchiveRoom`, or opens New
  room seeded with the enclosing checkout; that New room always targets
  the local daemon whatever room is active (#991, `fromLocalFolder`). A `skein://room/<id>[?harness=<id>]`
  link (#812; `?daemon=<daemonId>` since #986, absent = the local daemon) jumps to that room and harness like a notification click, with
  a notice when either is gone; one clicked inside a harness terminal is
  resolved in-app through `open_request_resolve_link` instead of the OS
  opener (#821). Single instance matters
  beyond this: two daemons on one `skein.db` each hold their own
  `RoomStore` and overwrite each other's rows without seeing the other's
  changes, and revoke each other's agent
  tokens; since #800 `skeind.lock` (taken only by skeind) prevents that,
  and a second app launch still forwards to the first. Resolution asks
  skeind for every stored room through the `rooms` `list` request. The scheme and the command are per build profile (`skein`,
  `skein-local`, `skein-dev`). The command installer is macOS/Linux
  only so far: a bundled macOS app is reached through a link via
  `open`, anything else by running the binary detached.
- **Git ops** go through `crates/skein-git`;
  `crates/skein-daemon/src/git.rs` (re-exported at `app/src-tauri/src/git.rs`) is a thin DTO layer. Anything richer
  than DTO glue belongs in the crate, where it's testable.
- **Plan usage** (#900): the status bar's plan segment shows the
  `rate_limits` Claude Code passes to its status line. Skein injects a
  wrapper (`--settings`, session-scoped) that runs the user's own status
  line and POSTs the JSON to `/api/harness/plan-usage`; the daemon's
  `PlanUsageState` keeps the latest report and the app mirrors it.
  Nothing else is read: no usage endpoint, no credentials. See
  docs/plan-usage.md.
- **Structured mode (#937, experimental, opt-in):** `Harness.frontEnd`
  (`pty`|`structured`, absent = PTY) is daemon-owned, written only by the
  `SetHarnessFrontEnd` room command, and only for kind `claude` (else
  `invalid_front_end`; switching to structured clears `launch` and
  `shellClaim`). A structured harness has no PTY: skeind runs the adapter
  `claude-agent-acp` (the user installs it, exact pin
  `PINNED_ADAPTER_VERSION`, or `structuredAdapterPath` in settings.json)
  over stdio and speaks ACP to it (`acp/`, `structured/`,
  `harness_runner/structured.rs`). The adapter chooses a new session's id,
  written back field-level. Phase, deferral, background tasks, subagents
  and action rows still come from the transcript tail. Permission opens
  from the ACP request and the plugin's hook ping is ignored for a
  structured record (`agent_api/phase_tap.rs`); dialogs are answered
  through the `structured` daemon requests (`permissions`,
  `permissionAnswer`, `cancelTurn`, never the agent API). A request no
  live session can take is answered `cancelled`, and a failed start ends
  the session at the permission sink, so no dialog outlives it (#1087).
  The adapter shows no folder-trust question, so before every start
  skeind refuses a folder that neither Claude Code's trust record (read
  only, `structured/trust.rs`, #1094) nor Skein's own `folder_trust` table
  covers (#1120). The view then shows a card listing what the folder
  brings; a yes (`folderTrustAccept`, checked against the report's token) is
  stored per host and starts the harness. No agent can answer. Prompts go out
  as `session/prompt` through the one deliverer
  (`prompt_delivery/structured_port.rs`). A view's terminal attach is
  refused with code `structured`. What the session does is a normalized
  update stream (#938/#939): `structured` `attach` opens it, the first item
  is `attached`, then the daemon's per-harness log of the current session
  (4 MiB cap, `seq` strictly increasing), then `live`; a client resets on
  `attached` and `started`. A resume is `session/load`: the adapter replays the
  conversation, logged between the `unknown` tags `skein_history_begin` /
  `_end` (#946, no wire change; history starts no turn in the view), and a
  failed start appends `skein_start_failed` (#964); the view is
  app/src/structured/ (see docs/structured-mode.md). A view's Claude-events
  detach keeps the adapters of a running structured session, and the send
  gate treats a structured record as running its tool whatever `launch`
  says. The record's agent is passed at session start (new and resume,
  `_meta.claudeCode.options.agent`) and the start fails loudly when the
  adapter does not confirm it. Session options ride the stream as
  `config_option_update` (the full list, `agent` dropped), with a snapshot
  logged right after `started` at each session start. The `structured`
  request `setConfigOption` sets one (`agent` is refused, `owned_option`);
  the reply's list is published into the stream and that is what every view
  follows. `model` and `effort` picks are saved in the daemon-owned
  `Harness.sessionOptions` and set again at each start (#963); other picks are
  session-only, and each start returns to mode Manual. See docs/structured-mode.md.

## Running it

    # First time:
    git config core.hooksPath .githooks
    git config blame.ignoreRevsFile .git-blame-ignore-revs
    cd app && npm install

Three build profiles (issue #21), each with its own bundle identifier
so APP_DATA / logs / config never bleed between them:

| Profile       | Command                     | Identifier                       | Label         |
| ------------- | --------------------------- | -------------------------------- | ------------- |
| dev           | `npm run tauri:dev`         | `com.timeloop-vault.skein.dev`   | Skein (dev)   |
| local release | `npm run tauri:build:local` | `com.timeloop-vault.skein.local` | Skein (local) |
| release       | `npm run tauri build`       | `com.timeloop-vault.skein`       | Skein         |

- **dev** — debug build, hot-reload, devtools; day-to-day feature work.
- **local release** — optimized bundle beside the daily driver without
  touching its state. Its exe is `skein-app-local.exe` (`mainBinaryName`,
  #293): the NSIS installer refuses while *any* process of its own exe
  name runs, so a shared `skein-app.exe` blocked installing it beside
  the release. Release keeps `skein-app` for the updater and existing
  installs; dev needs nothing, since `tauri dev` never renames.
- **release** — what the GitHub pipeline ships. Releases are cut by
  publishing a GitHub Release with a `vX.Y.Z` tag; `release.yml`
  builds macOS (Apple Silicon only) / Windows / Linux, attaches
  installers + the updater's `latest.json`, and patches the version
  into the build. The `0.1.0` version strings in tauri.conf.json /
  package.json / Cargo.toml are placeholders — do NOT "fix" them.
  Builds are OS-unsigned; the in-app updater verifies its own
  minisign signature (Settings → About → Check for updates).
- `scripts/local-bundle.sh` (macOS) builds and Finder-launches a
  bundled .app for reproducing installed-app-only bugs — note it uses
  the *release* identifier, so it shares the daily driver's state.

App data dirs on Windows:
`%APPDATA%\com.timeloop-vault.skein\` (release),
`%APPDATA%\com.timeloop-vault.skein.dev\` (dev),
`%APPDATA%\com.timeloop-vault.skein.local\` (local release).
To reset persisted state for a profile, delete every `skein.db*`
file in its dir — `skein.db`, the WAL sidecars `skein.db-wal` /
`skein.db-shm`, and the `skein.db.bak` / `.bak.1` snapshots (#167).
Deleting `skein.db` alone can pair a stale WAL with the fresh file
and corrupt it.

Rust logs: daily-rotating `skein.log.*` in the profile's log dir +
stderr; `RUST_LOG` overrides the default `info` filter.

**Driving a dev Skein from an agent (Windows).** Full recipe in
`docs/e2e-dev-driving.md` (isolated e2e profile, CDP on port 9223,
the agent API from a shell harness); macOS isn't covered yet.

- Isolate: never launch a second app on an identifier that is already
  running — single-instance forwards the launch and exits, and two
  Skeins on one `skein.db` erase each other's rooms. Dev's vite port
  1420 is `strictPort` and may belong to another worktree. Use the e2e
  config override (own identifier, port and deep-link scheme).
- Stop only by PID: the dev exe is `skein-app.exe`, like the release.
  Stop processes and pick windows only by a PID you captured (or its
  child chain under this worktree's `target\debug`), never by name or
  title.

## Conventions

- **Rust:** edition 2024. `unsafe_code = "forbid"` (except
  skein-winnotify, skein-webshot, skein-sysload, skein-procprio and skein-pipe, see Layout;
  skein-daemon keeps `forbid` although it has its own `[lints]` table, which
  also allows `missing_errors_doc`/`missing_panics_doc` because it is app code
  moved as-is). Clippy pedantic
  warn, `-D warnings`. Tauri commands collapse `GitError` / `PtyError`
  to `String` at the boundary — they round-trip via JSON anyway.
  The toolchain is pinned in `rust-toolchain.toml` (currently 1.99, also
  the MSRV) and bumped deliberately in its own commit, not by whatever
  `stable` a machine auto-updates to.
- **TS:** strict, `noUncheckedIndexedAccess`,
  `exactOptionalPropertyTypes`. Biome with tabs + double quotes — run
  it from `app/` (`cd app && npx biome check .`), never from the repo
  root with a path argument.
- **File size** (epic #452). Rust: a file stays well under 1,000 lines
  counting its in-module tests; new files aim for ≤600, and a large
  test module moves to a sibling `tests.rs` (`#[cfg(test)] mod tests;`).
  TS/TSX: components, hooks and modules stay under 400 lines, aiming
  for 250; `*.test.ts` is exempt but splits by concern once large. CSS:
  one stylesheet per component or area, co-located and imported by it,
  plus a small tokens/base file; none over 500 lines, and no new rules
  in the global `styles.css`. Creating or growing a file past its limit
  means splitting it by concern, not adding to it — along the questions
  a reader has, not by layer (`review_surface/` is the precedent). The
  pre-commit hook warns, never blocks, on staged files over the limit;
  files already over it sit in `.githooks/size-allowlist` tagged with
  their refactor issue (#453–#462) and warn only if they grow. A
  refactor PR deletes its entry.
- **Tests live with the code that owns them.**
  `crates/skein-git/tests/` has ~90 integration tests against tempfile
  repos; `crates/skein-harness` has ~250 in-module tests;
  `crates/skein-review` has ~50; `crates/skein-daemon` has ~2,700
  in-module tests on Windows (db persistence, spawn-env merging, resume
  probes, harness JSONL/SSE parsers, pty, the agent API, …); `crates/skein-proto` has ~75 (harness_kind, the room wire types, the request and wire golden tests);
  `app/src-tauri` has ~70 in-module unit tests that run on Windows
  (the client-only code: open requests, CLI shim, updater proxy, terminal paths, perf); in both, more sit
  in source `cfg`-gated per OS (#202). All run in the hook
  and CI, but **`cargo test --workspace` does NOT reach the tauri
  crate** — it is excluded from the workspace (#168), so the hook runs
  it via a second `--manifest-path`. Same for fmt and clippy. The
  frontend has vitest (`cd app && npm test`, in the hook and CI), but
  coverage is thin and nearly every shipped regression has lived in the
  frontend. New suites are `src/**/*.test.ts`, node environment, no
  DOM; pure modules are the cheap wins, so prefer extracting logic out
  of App.tsx over reaching for jsdom.
- **Never spawn a bare `git` in a test.** Build fixture repos with
  `git2`, which takes the path as an argument — the way `review.rs`,
  `review_surface/signoff.rs` and `agent_api/review_tests.rs` (in skein-daemon) all do. **Git
  exports `GIT_DIR` (and `GIT_INDEX_FILE`) to every hook it runs**, so
  a test spawned from the pre-commit gate inherits them and a
  `Command::new("git")` in a `TempDir` silently operates on *this
  repository* instead: `git init` re-initialises it and sets
  `core.bare = true` on the config every worktree shares — which reads
  from outside like the `.git` folder vanished — `git config` writes
  test identity into it, and `git commit` commits the work in progress
  onto the branch under test. All three happened on 2026-09-09. Any
  future code that does spawn git, in tests or in production, must
  `env_remove` `GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`,
  `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_NAMESPACE` and `GIT_PREFIX`
  first; `2bcae5a` (tag `archive/214-land-actions`) has that, tested.
- **Issues drive the work.** Commit messages name the issue
  (`fix(#158): …`). The chapter/phase system ended with chapter 8;
  plan docs are history, not instructions. Parked ideas live in
  [`docs/backlog.md`](docs/backlog.md) — read it before adding to any
  plan; things there move to GitHub issues when they become real.
- **Branch, commit and PR conventions live in `.claude/skills/`** —
  `git-workflow` (branch naming, commit subject/body, trailers,
  staging hazards) and `pr-workflow` (PR body shape, stacked PRs, the
  post-squash-merge rebase). Read the relevant one before committing or
  opening a PR rather than reconstructing the format from `git log`.
  Two traps they exist to prevent: `gh` has no `--body @-` (that
  silently sets the body to the literal string `@-` — use
  `--body-file -` and verify), and a squash-merge orphans every
  stacked branch below it. Agents squash-merge their own PRs once the
  Skein sign-off covers the PR head and the PR is green (per
  `pr-workflow`). GitHub deletes a PR's head branch on merge (the repo's
  `delete_branch_on_merge` setting), so agents only check it is gone
  and delete a remote branch only if it survived the merge; the local
  branch and worktree stay until the worktree-sweep skill removes them.
- **A change to `PROTO_VERSION` strands paired remote hosts** until each
  runs `skeind update`, so the release notes must say so (docs/remote-mode.md,
  "Release-notes rule").
- **Keyboard shortcuts** only via the `BINDINGS` table in
  `shortcuts.ts`; prefer letters/digits (Swedish layout — AltGr =
  Ctrl+Alt collides with punctuation chords) and agree bindings with
  Stefan before committing. User rebinding is not planned.

## Current state

Chapters 1–8 all shipped: real PTYs and worktrees, sqlite-persisted
rooms with archive/reopen, harness conversation resume across restarts,
the Live Context right pane, notifications (badge/toast/OS), Windows +
Linux support, keyboard-driven navigation, distribution with in-app
auto-update, a `files` harness with a CodeMirror editor, the review
surface (baseline, review pane, agent API + MCP server, sign-off, config
injection), and Claude subagent awareness — a feed row for a finished
delegation, permission clearing for a subagent's own dialog (#276), and
an end-of-turn deferral so a harness with subagents still working reads
"delegating" rather than a premature "waiting" (#277).
Remote mode has shipped too: a desktop client attached to skeind daemons
on other hosts over TLS + WebSocket with per-device tokens (user doc:
docs/remote-mode.md).
What is open, what is next and what is known-weak is on GitHub — see
"Where the work is" at the top. `git log` records what landed and when.

## Design references

For UI conventions the design archive in `docs/design/` is the source
of truth — start with `docs/design/skein/project/Skein Prototype.html`
and the chat transcript in `docs/design/skein/chats/chat1.md`.

For the right-pane **Live Context** stack (issue #80), the authority
chain from most to least binding:

1. Shipped code in `app/src/liveContext/` (`payload.ts`, `rows.tsx`,
   `toolRows.tsx`, `store.ts`)
2. `docs/live-context-d2-buildmap.md` — payload shapes and kind
   dispatch. **The #1 trap:** the handover's row-catalogue labels
   (`edit`, `read`, `bash`, `todowrite`, …) are NOT backend `kind`
   values; real dispatch is `row.kind` (`tool_call` / `patch` /
   `plan_change` / …) then `payload.tool`, with
   `payload.is_error === true` short-circuiting to the error row. A
   naive `switch(row.kind)` on handover labels matches nothing.
3. `docs/live-context-handover.md` — design/UX intent, row treatments
4. `docs/live-context-design-brief.md` (rationale) and
   `docs/live-context-recon.md` (raw payload provenance) — historical
