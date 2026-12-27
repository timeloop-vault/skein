# pty

Harness processes on real PTYs (portable-pty) and the daemon-owned terminal. PTYs
live as long as skeind, not the app or any view.

`frames/` = `FrameHub` (one engine, N viewers, one size owner) and the frame
scheduler; `engine/` = `TerminalEngine` over `alacritty_terminal`; `redraw/` = grid to
VT-subset frames; `output_path.rs` wraps the hub; `tree.rs`, `priority.rs`,
`procscan.rs` act on the child's processes; `observer.rs` taps output and exit.

## Threads (four per spawn)

- reader: blocking `read()`, never calls a sink;
- frame scheduler: batches into the engine. A chunk after a quiet spell is cut at
  once (keystroke echo); a firehose is cut at most once per tick;
- writer: owns stdin (#171). `PtyManager::write` only sends on a channel, so a child
  that stops reading cannot block write/resize/kill of other PTYs;
- waiter: `child.wait()` then `Exit`. Load-bearing on Windows: ConPTY keeps the read
  pipe open after the child exits. It waits at most 250 ms for the last frame, then
  sends `Exit` anyway.

## Terminal (frames are the only path, #810)

- Views get `grid` events and VT-subset frames, never raw bytes. Do not re-add a raw
  path or a client-side screen parser. A view follows `grid` and only proposes sizes.
- With no view the engine still parses, keeps the screen and answers device queries
  (ConPTY's first cursor query too). An attach starts with `grid` and a full redraw,
  with no repaint resize. History is 5000 rows.
- The daemon reads its own screen (#809): `PtyObserver::wants_screen` / `screen`, and
  bracketed paste from the engine (`PtyPort::bracketed_paste`). No PTY reads as no
  bracketed paste, so the send gate refuses.
- A re-attach without a detach replaces the same connection's earlier viewer of that
  PTY (#886), keyed by `StreamSink::client_view` (connection + stream open order).
- Viewer attach ids are daemon-wide and clock-seeded (#902), so a late detach from a
  replaced PTY matches nothing. Keep them below 2^53 (JS numbers).
- One hub lock covers engine, viewers and owner; observer and reply callback never
  run under it. Observers must be quick.
- The engine runs behind `catch_unwind` so a parser panic does not take the PTY.
- Design: `docs/skeind-terminal-design.md`, "The frame", "Attach, reconnect, several
  viewers", "T-6 as built".

## Process tree and priority

- Stopping a harness ends the whole tree (#190): Windows job object, Unix process
  group. Attached just after spawn, so what starts before is outside it. Limits
  (breakaway, `setsid`): module docs of `tree.rs`. `PtyManager::kill` and
  `terminate_bound` end the tree.
- `priority.rs` applies `SpawnSettings.lower_harness_priority` after spawn (#596) so
  harness builds do not starve the desktop (portable-pty has no creation flags; what
  the child starts before the call keeps normal priority).
- `procscan.rs` (#517): while the pane is in shell mode, finds an opencode restarted
  there, on output ticks, **only among that PTY's descendants** (never a pane sharing
  the cwd); the app acts on it (`opencodeShellFollow.ts`). It matches argv[0]'s basename (the npm shim's
  `node` hop does not count).

## opencode spawn (`opencode_prepare.rs`, #730)

- The version-exact session check lives here (#679): v2 `--session <unknown>` creates
  an empty session silently, and a v1 session made after v2's migration is invisible
  to v2. A stored id the running version cannot see is dropped, the session starts
  fresh and the spawn result carries `sessionNotice`.
