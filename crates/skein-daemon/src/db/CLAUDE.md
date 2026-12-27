# db

The daemon's sqlite layer (`skein.db`): rooms as one JSON blob per row (table `sessions`, a
legacy name), the two harness logs (`harness_events`, `harness_actions`), review
(`review_baselines`, #211), `sessions_quarantine` (#167), mail, devices and usage tables. One `impl
Database` file per concern.

## Adding a table or column

- Every new table goes in exactly one of `SNAPSHOT_TABLES` or `SNAPSHOT_EXCLUDED`
  (`snapshots.rs`; a test enforces it). Leave out logs and rebuildable data, and anything a
  restored `.bak` must not bring back (devices, peer credentials, folder trust). Markers and
  to-dos about an excluded table are excluded with it.
- A table with `room_id` also goes in `ROOM_KEYED_TABLES` (`sweep.rs`) and needs an index
  leading with `room_id` (#237, #658), or deleted rooms leave rows for good.
- No version table: add a column with `ADD COLUMN` behind a `PRAGMA table_info` check.
- `harness_events` is phase transitions; everything else in the feed is `harness_actions`
  with a `kind` and a JSON payload.

## Mail between daemons

A peer's room id can equal a local one. Every query keyed on a sending room compares the
pair (`from_daemon_id`, `from_room_id`); NULL is this daemon.

A send's caps are counted in the insert's own transaction (`mail_caps.rs`), and a delivery
notice is written in the transaction that ends its outbox row (`mail_undelivered.rs`), so
there is exactly one. Do not split either into separate calls.

## Connection

- `skein.db.bak` / `.bak.1` snapshots (#167): see `../room_store/CLAUDE.md`, "Loading".

- All writes go through one mutex-held connection (`timed_lock.rs` warns on slow users), in
  WAL with `synchronous=NORMAL` (#638). Long reads use `usage_reader()`, a read-only
  connection of their own.

## Telemetry roll-up (#344, `telemetry/`)

`UsageReader::telemetry_rollup` (request `telemetry.rollup`) is the one aggregation every
cost surface must call; do not write a second one in TypeScript.

- Three row families: an `api_usage` row gives tokens, cost and calls; a Claude `turn_cost`
  row gives turns only, by `request_id`; an opencode or Hermes `turn_cost` row gives the
  cost the tool reported, never re-priced.
- Each `source` counts once within the asked scope, before the window applies (Hermes rows
  share one constant source, so each counts).
- Undated rows count only in the `all` window and are otherwise reported in `undated`.
  `unpricedCalls` = calls with no known cost.
- Days are the daemon host's local calendar days: a remote daemon answers in its time zone.
- `incompleteHarnesses` is absent until the #343 pass has completed. The `upstream` check
  (`cost_state` against our price) covers all sessions of a harness and ignores the window.
- No index was added for it: on a real 734k-row table, all rooms took about 0.15 s for
  today and 1.5 s for all time, warm.
