# usage_rebuild

One-off passes, on the `skein-usage-rebuild` thread 60 s after the rooms load, that repair
stored cost history: missing Claude `api_usage` rows from transcripts (#343), and old
opencode v1 cost rows (#1117). Each has its own "done" marker (`usage_rebuild_state`,
`opencode_cost_repair_state`); per-harness outcomes are in `usage_rebuild_harness`.

## Claude rebuild

- Started only by skeind's `run.rs`, never by `Daemon` itself, so no test reads the real
  `~/.claude`. `UsageRebuild::run` can be called again: it only writes what is missing.
- Covers every stored room, archived too, and harnesses closed out of their room.
- A transcript belongs to a harness whose record names the session, or whose stored
  `turn_cost`/`tool_call` `source` is one of its assistant row uuids. That is how earlier
  sessions are found: the rows store no session id.
- Each response goes to the owner that started last before it. Start = the later of the
  first action and the first phase event, so turns from before the harness are skipped.
- The last response of a file written in the last 10 minutes is left to the live tail. A
  pass that left any runs once more 11 minutes later, then sets the marker. A failed run
  sets none.
- Reports count `incomplete` (`usage_history_incomplete_count`), not `status`: Claude Code
  deletes old transcripts, and a missing one whose usage is all recorded is complete.
- Emits no events and leaves review baselines alone. Reads go through `UsageReader`, so the
  pass never holds the connection lock while reading.
- opencode is not rebuilt: its `turn_cost` rows are per step.

## opencode v1 repair (`opencode_costs.rs`, #1117)

- Old rows have no `source`, time or model. They are read back from opencode's own store
  (read only) and get time, `source`, `model`, `provider`, `session_id`.
- A row changes only when its step is certain; any read error fails the pass, since a
  skipped step could make a match look unique.
- An unmatched row keeps `timestamp_ms` 0. Two rows of one step share a `source`, so a
  report must count each `source` once.
- Live `step-finish` rows carry the event time and the part id as `source`; backfill skips
  a step by that id (older rows without one: by content), never by the timestamp watermark
  (`harness_actions_opencode/step_key.rs`).
