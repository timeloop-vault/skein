# Plan usage (#900)

The status bar shows how much of the Claude subscription's limit windows
is used, for example `plan 5h 23% week 41%`. This doc says where the
numbers come from, how the source is wired in, and what it cannot do.

## What it shows

One segment in the status bar (`app/src/PlanUsageSeg.tsx`), with three
states (`describe` in `app/src/planUsage.ts`):

- **Unknown**: `plan —`. Nothing has been reported since skeind started.
  The first report arrives with a Claude harness's first API response.
- **No limits reported**: `plan · no limits reported`. A report arrived
  but has no live window: it listed no limits, or every window has passed
  its reset time.
- **Windows**: one entry per window, such as `5h 23%`, colored at 75% and
  90%. The tooltip adds the time to reset.

Once the report is 10 minutes old the segment adds `as of 12m ago` (or
`3h ago`). The segment re-reads the clock every minute.

## Where the data comes from

Only one source: the `rate_limits` object in the JSON Claude Code pipes
into its documented `statusLine` command. Skein does not call an
undocumented usage endpoint, does not read Claude's credentials and does
not estimate usage from transcripts. If Claude Code does not report it,
Skein does not show it.

## The flow

```mermaid
flowchart TD
    A["Claude Code runs its statusLine command"] --> B["skein-statusline.sh wrapper"]
    B -->|"same stdin"| U["user's own status line command"]
    U -->|"output passed through unchanged"| O["status line text"]
    B -.->|"side branch: throttled background POST"| R["POST /api/harness/plan-usage in skeind"]
    R --> S["PlanUsageState: latest report, expiry"]
    S -->|"skein://plan-usage event"| M["app mirror: planUsageMirror"]
    S -->|"plan_usage_snapshot request"| M
    M --> G["status bar segment: PlanUsageSeg"]
```

Caption: how a status line refresh becomes the plan segment. Renders the
sections below and the source files named in them; non-normative, the
text is authoritative.

1. Claude Code runs its status line command, with a JSON document on
   stdin.
2. That command is the wrapper `skein-statusline.sh`. It reads stdin once.
3. It runs the user's own command with the same stdin and prints its
   output unchanged. Claude Code sees the user's line, not Skein's.
4. On the side, if the JSON has `rate_limits`, it posts the JSON to
   skeind in the background, at most once per 10 s per harness.
5. The route stores the report in `PlanUsageState` and emits
   `skein://plan-usage` when the windows changed or 60 s passed.
6. The app mirror listens first, then asks `plan_usage_snapshot` for the
   current report; the newer `reportedAtMs` wins.
7. The status bar segment renders the mirror.

## How it is injected

A Claude Code plugin cannot carry `statusLine`, so the wrapper rides the
single `--settings` flag, merged into the one JSON object that also holds
the wheel setting (`settings_json` in
`crates/skein-daemon/src/harness_config/statusline.rs`,
`claude_settings_args` in `crates/skein-daemon/src/harness_config.rs`).
It is session-scoped: nothing is written to disk or to the worktree. It is
added only when the Claude config injection is on (Settings, Shell &
environment), for a Claude harness with the room's identity
(`statusline_plan`). The wrapper script ships in the Claude plugin bundle
at `app/src-tauri/harness-config/claude-plugin/statusline/skein-statusline.sh`
and the command is `sh "<path>"`.

The `--settings` layer replaces the user's whole `statusLine` for the
session. So skeind finds the user's own command at spawn, looking at
project local (`.claude/settings.local.json`), then project
(`.claude/settings.json`), then user settings
(`<CLAUDE_CONFIG_DIR or ~/.claude>/settings.json`). Only a `command` type
with a non-empty command counts. Managed settings are not read. The
command goes to the wrapper in `SKEIN_USER_STATUSLINE` (set by
`apply_statusline_env` in `crates/skein-daemon/src/pty/env.rs`, removed
when there is none), and `padding` and `refreshInterval` are copied into
the injected `statusLine`. A change to the user's status line takes effect
at the next harness start.

## The windows

Windows are taken by key from `rate_limits`, not from a fixed set
(`parse_windows` in `crates/skein-daemon/src/plan_usage.rs`). Each needs a
`used_percentage`; `resets_at` (epoch seconds), `used_usd`, `limit_usd`
and `period` are optional. Order is `five_hour`, `seven_day`, other keys
by name, then `spend_limit`.

`windowLabel` in `app/src/planUsage.ts` names the known keys: `five_hour`
is `5h`, `seven_day` is `week`, `spend_limit` is `spend`, a
`seven_day_<x>` key is `week · <x>`, a `five_hour_<x>` key is `5h · <x>`.
Any other key is shown under its own name with underscores as spaces.

A window ends when its `resets_at` passes: the daemon drops it from the
snapshot and the segment hides it. A window with no `resets_at` stays.

Usage is per account, so the latest report from any Claude harness wins.
The report is held in memory only. After skeind restarts the segment is
unknown until a Claude harness reports again.

## Observed on Claude Code 2.1.339 (2026-12-08)

- The `rate_limits` object is absent until the session's first API
  response, so a fresh harness reports nothing yet.
- A subscription plan with a per-model weekly limit reported only
  `seven_day`. A per-model bucket is not in the status line input, so it
  cannot be shown. If Claude Code starts passing one, it appears with no
  Skein change.

## Limits

- One POST per 10 s per harness, tracked by a stamp file in
  `$XDG_RUNTIME_DIR` (else `$TMPDIR`, else `/tmp`) named after the harness id.
- The daemon broadcasts only on a change, or every 60 s.
- A Claude restarted from a harness's post-exit shell has no wrapper,
  because the settings are on the spawn's command line.
- A managed `statusLine`, or managed `disableAllHooks`, can override or
  silence the wrapper; Skein does not read managed settings.
- The wrapper needs `sh` and `curl` on the PATH of the harness.
- Any holder of a room token, including an agent in that room, can post a
  report, and the latest report wins account-wide; this is accepted
  because the figure is display only.
- An expired window can stay visible for up to a minute, because the
  segment re-renders once a minute.
- The daemon treats a `resets_at` above 1e11 as milliseconds.

## Where the code is

- `app/src-tauri/harness-config/claude-plugin/statusline/skein-statusline.sh`
  the wrapper.
- `crates/skein-daemon/src/harness_config/statusline.rs` resolving the
  user's status line and building the `--settings` JSON.
- `crates/skein-daemon/src/plan_usage.rs` parsing and `PlanUsageState`.
- `crates/skein-proto/src/plan_usage.rs` the wire types.
- `app/src/planUsage.ts` (view model), `app/src/planUsageMirror.ts`
  (mirror), `app/src/PlanUsageSeg.tsx` (segment).
- The route and the `plan_usage_snapshot` request: see
  [agent-api.md](agent-api.md), "The plan-usage report (#900)".
