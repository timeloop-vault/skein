# harness_events_claude

Tails a Claude session's JSONL transcript and its subagent files, emitting `ClaudeEvent`s and
`harness_actions` rows. The file-by-file map is the module doc in
`../harness_events_claude.rs`. Best-effort: a failed attach falls back to the idle heuristic.

## Source and parsing

- PTY mode pre-allocates the session uuid (`--session-id`), so the path is known:
  `~/.claude/projects/<encoded-cwd>/<sid>.jsonl`, 50 ms debounce. In structured mode the
  ACP adapter chooses the id.
- Store paths and row shapes live in `crates/skein-harness` (#209). Fix parsers there, not
  here, so the app and standalone cost tooling stay in sync.
- Events feed `harness_phase/` (and a client's own channel). Actions become rows; only live
  rows broadcast `harness-action` and capture a review baseline. Backfill does neither:
  replaying history is when HEAD has already moved past the edit.
- Backfill on attach inserts rows newer than the newest persisted timestamp. `api_usage`
  rows bypass that watermark (and are excluded from it): they can be written out of
  transcript order, and the unique index dedupes them.
- #854/#336: a mid-turn tail written before this process was spawned is reported as
  `AwaitingPrompt`; a resumed `claude` writes nothing until the user acts, so nothing else
  would correct `running`.

## Subagents (#276, epic #298)

- The main transcript carries no subagent rows. Each delegation has its own
  `<sid>/subagents/agent-<id>.jsonl`, with an undocumented `.meta.json` sidecar.
- The live set is re-derived from those files on every attach. Do not replace this with
  `SubagentStart`/`SubagentStop` hooks: a hook-fed id set drifts with nothing to repair it,
  and upstream `SubagentStop` is reported not to always fire (#309). Nothing polls mtime.
- When a subagent counts as finished is decided by `SubagentLifecycle` in
  `crates/skein-harness`, shared by the live tail and the attach scan.
- `subagent_end` is the only feed row subagents add (the main transcript's `Agent` call
  already shows the delegation; a background one has nothing else marking its end). It is
  written from live ticks only.
- A `None` subagents dir is a silent no-op: subagent telemetry never affects the main tail.
- `SubagentStart.initial` is true only for the disk-seeded attach batch; the deferral does
  not count those.

## Background tasks (#445, #446)

- Every row of the main file and of every subagent file is fed to the tracker.
- Attach re-derives with `initial: true` and trusts the `.output` trailer
  (`[exited with code N]` / `[killed]`) only when present: a hard-killed `claude` writes
  none and its child keeps running (verified 2026-09-30).
- Every end, event or row, is gated on an announced start (`announced`): each announced
  start gets exactly one end, and an unannounced task gets nothing.
- A task whose launching subagent exits ends as `subagent_ended`: an event, no
  `background_end` row.

## Usage rows (#341, #1116)

- Cost data is one `api_usage` row per API response, unique per harness and `message.id`.
  `turn_cost` is only the end-of-turn marker.
- A response is closed by the row after it, so the last one of a session or subagent is
  written only after its file has been quiet 10 min (`SETTLED_MS`): a partial row would
  block the final one through the unique index.
- `usage_close.rs` (`skein-usage-close`, every 60 s) closes the attached tail's own fold.
  A detach stores a `usage_close_pending` to-do instead; it survives a daemon stop and
  credits nothing written after the detach. An attach also records the closed responses
  already in each subagent file.
