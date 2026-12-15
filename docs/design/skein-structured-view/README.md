# Structured view prototype

## What this is

A design prototype for #938: the experimental structured view for the
opt-in structured (ACP) mode from #937. Static React from CDN; no app
code, nothing talks to skeind.

Open it in the Skein design harness, entry `Structured View Prototype.html`.
It needs network for the unpkg scripts and Google Fonts, same as
`docs/design/skein/project/Skein Prototype.html`.

The "prototype states" bar at the top is not part of the design. It has:

- `permission pending`: a turn is running and a permission request waits.
- `running`: a turn streams, no request.
- `idle (end_turn)`: the turn ended.
- `cancelled`: the turn ended with `stopReason: cancelled`.
- `just reloaded`: only the replayed history, with a truncated start.
- `slash completion`: the idle view with `/co` typed in the prompt box.
- `2 pending`: fakes a second request in the permission state.
- `light theme` / `dark theme`.

## Where the ten items of #938 show

| # | Item | State to pick | Rendered by |
| - | ---- | ------------- | ----------- |
| 1 | `agent_message_chunk` as Markdown with real links | `idle (end_turn)`, final message; `running` for the streaming caret | `sv-markdown.jsx`, used by `sv-transcript.jsx` |
| 2 | `agent_thought_chunk`, collapsed | any, the "thought" row near the top of the turn | `SvThought` in `sv-transcript.jsx` |
| 3 | `tool_call` / `tool_call_update`: diffs, terminal output, grouped by parent | `idle (end_turn)`: the Edit row (diff), the test and biome rows (output), the two sub-agent groups | `sv-toolrows.jsx`, `sv-diff.jsx` |
| 4 | Permission buttons from the request's options | `permission pending`; `2 pending` for the queue | `sv-permission.jsx` |
| 5 | `plan` feeding the Plan card | any; the card is in the right pane, and a plan row sits in the transcript | `sv-plan.jsx`, `SvPlanRow` in `sv-toolrows.jsx` |
| 6 | Prompt box with cancel driven by `stopReason` | `running` (Cancel, Esc, type and hold), then `cancelled` | `sv-prompt.jsx`, `SvTurnSep` in `sv-transcript.jsx` |
| 7 | `available_commands_update` slash completion | `slash completion` | `sv-prompt.jsx` |
| 8 | `usage_update` context meter | any; the meter is in the header bar, click it for the numbers | `SvContextMeter` in `sv-header.jsx` |
| 9 | Mode and model pickers | any; both are in the header bar | `SvPicker` in `sv-header.jsx` |
| 10 | `user_message_chunk` history replay | `just reloaded`; in the others the first turns are replayed | `SvReplayDivider`, `SvTruncatedNotice` in `sv-transcript.jsx`, data in `sv-data-history.jsx` |
| - | Open in terminal | any; the header button, and "Back to structured view" in the terminal | `sv-header.jsx`, `sv-terminal.jsx` |

## Layout decisions

- The view replaces the terminal in the harness column and the right pane
  is unchanged. Why: the room, tabs and Live Context keep working as they
  do for a PTY harness.
- One 32px header bar holds mode, model, context meter and the terminal
  switch. Why: the things about the session sit in one fixed place and
  the transcript gets the height.
- The transcript is pinned to the latest content, with a "latest" pill
  when scrolled up. Why: a chat is read from the bottom; "just reloaded"
  starts at the top on purpose.
- Sub-agent calls group under their parent through `parentToolCallId`.
  They are collapsed when finished and expanded while running; a long
  group shows its first 3 and last 3 children. Why: the delegation is one
  fact, and its steps are there when you look for them.
- Diffs and terminal output expand in place. Why: you keep your place in
  the transcript.
- Turn separators carry the stop reason, the duration and the tool call
  count. Why: it answers "how did that turn end" without opening anything.
- Stream cases are shown: the truncated-history notice, the unknown update
  row (raw JSON on expand), the harness-restarted divider and the replay
  divider. Why: each is a state the stream really produces, and none may
  look like an empty or broken view.

## Decisions made with the user on 2026-12-15

- The permission request is docked above the prompt box, not inline.
  Why: it is visible however far the transcript is scrolled. A second
  request queues as "1 of 2". The transcript keeps a one-line marker.
- Buttons are built from the request's options in the order given. Each
  is labelled with the option name verbatim and styled by `kind` only,
  with a neutral style for an unknown kind. Why: the adapter owns the set
  of answers, and a fixed set of buttons would drift from it.
- Type and hold during a turn. Enter with text keeps the message in the
  box, read-only, with a "queued" pill and an "×" ("unqueue") that makes
  it a draft again. It is sent when the turn ends. A cancelled turn keeps
  it as a draft. Why: the daemon's send gate refuses a prompt mid-turn,
  so the view holds it client-side.
- Agent prose is in the sans font; tool rows, code, prompts and controls
  are mono. Why: long answers read better, and prose stays distinct from
  tool rows.
- Open in terminal is allowed while a turn runs, with a warning that it
  interrupts the turn. Why: it is the escape hatch while the view is
  experimental.
- One mode at a time: the switch restarts the harness on the same
  session. Why: both front-ends on one live session was not tested and is
  not proposed (`docs/structured-harness-recon.md`, Q3).

## How it reuses Live Context

- Row grid and glyph table: `app/src/liveContext/Row.tsx`,
  `app/src/liveContext/Row.css`.
- Per-tool rows: `app/src/liveContext/fileRows.tsx`,
  `app/src/liveContext/workRows.tsx`,
  `app/src/liveContext/errorRows.tsx`.
- The result preview block, for terminal output and raw content:
  `app/src/liveContext/ResultPreview.tsx`,
  `app/src/liveContext/ResultPreview.css`.
- The Plan card, unchanged (`app/src/liveContext/PlanCard.tsx`), fed by
  `plan` updates.
- Diff lines come from the Review pane: `app/src/review/DiffBody.css`.
- Tokens: `app/src/tokens.css`.
New, because Live Context has no equivalent: Markdown prose, the thought
row, the grouping rail, turn separators, the permission dock, the header
bar and the prompt box.
Deliberate differences:

- The permission marker uses "!" in the permission status colour, the same
  as the status dot. Live Context's "⏵" is the mode-change row, which this
  view also uses for `current_mode_update`.
- The time column is 46px so HH:MM:SS fits.
For the build: one row renderer should serve both the transcript and the
Activity card. The prototype's Activity card shows this
(`SvToolRowCompact` in `sv-toolrows.jsx`).

## Data names

Update tags (`sessionUpdate`) follow #939's HarnessUpdate: the ACP session
update names (`user_message_chunk`, `agent_message_chunk`,
`agent_thought_chunk`, `tool_call`, `tool_call_update`, `plan`,
`available_commands_update`, `current_mode_update`, `usage_update`) plus
Skein's own `turn_ended`, `permission_request`, `permission_resolved` and
`unknown`.

Stream items (`streamItem`) come from the daemon stream being built for
#938: `attached {truncated}`, `live`, `session_started`, `session_ended`.

`durationMs`, `seconds`, `agentType`, `startLine`, the timestamps and the
`derived`, `cancelled` and `defaultOpen` call fields are prototype
conveniences, not protocol. The sample calls are stored already merged;
a real stream sends `tool_call` and then `tool_call_update`s. See the
comment at the top of `sv-data-util.jsx`, and keep it and this list
consistent. The grouping key is a neutral `parentToolCallId`, which the
claude adapter fills from `_meta.claudeCode.parentToolUseId`.

## Not covered

- Image and audio content blocks, and resource links in messages.
- A lost daemon connection: the stream ending with no `session_ended`.
- Error states of the adapter (not installed, wrong version, crash).
- Harness kinds other than claude.
