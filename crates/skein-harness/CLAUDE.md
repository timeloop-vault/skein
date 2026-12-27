# skein-harness

Tauri-free, read-only reader for the stores the harnesses keep on disk: Claude Code JSONL,
`opencode.db`, Hermes `state.db` (#209). The app and standalone cost tooling share it.

## Modules

- `claude/`: paths, rows, usage, cost-state, subagent discovery and lifecycle, background tasks
  (#444), local slash commands (#463), real user prompts (#723), one row per API response.
- `claude/inputs.rs`: everything a user asked in a session, uncut: prompts, slash commands,
  queued prompts, answers, tool results, compaction. Unparsed lines are counted (#1128).
- `opencode/`: v1 (`session`) and v2 (`session_v2`) tables, SSE, version probe (#675, #679).
- `hermes/`: sessions, messages, hooks, work (#624).
- `agents/`: which agents each CLI accepts at `--agent` (#246). Note `agents::claude` is agent
  discovery, `crate::claude` is the session store; same for opencode.
- `pricing.rs` + `pricing/pricing.toml`: model prices (#258).

## Rules

- Store paths and row shapes live in this crate (#209): parser fixes go here, not in the adapters
  in skein-daemon, so the app and the cost tooling stay in step.
- The harnesses own their stores and agent files; never write to them. SQLite is opened
  read-only, so a running tool is never contended.
- The row shapes belong to the tools, not to Skein: read defensively and skip what you do not
  recognise.
- Agent names come from the CLI itself, never from globbing config dirs, which drifts silently
  (#246). Claude: an unknown `--agent` makes it list its own set. opencode: `agent list` (v1),
  `debug agents --standalone` (v2). Disk parsing only adds the description and the `tools`
  allowlist, which decides whether an agent can see Skein's MCP tools (#215).
- Spawn probes through `agents::clean_command`: it strips the `GIT_*` variables a git hook
  exports and hides the console window on Windows (#263).
- An unknown model has no price: `None`, never a guess (#258). `pricing` is also used by
  `harness-cost` in the separate agents repo, so keep changes additive.

## Claude subagents and turns

- The main transcript carries no subagent rows (zero sidechain rows in every session sampled);
  the `isSidechain` filters are defensive legacy. Each delegation has
  `<sid>/subagents/agent-<id>.jsonl` plus an undocumented `agent-<id>.meta.json`
  (`agentType`/`description`): every field optional, unknown keys ignored on purpose, the shape
  belongs to Claude Code (#276).
- `SubagentLifecycle` (shared by live tail and attach scan): a subagent has no user to await, so
  its end of turn is its exit: a terminal `stop_reason` (`end_turn`/`stop_sequence`/`max_tokens`),
  verified 221/221 on real transcripts.
- Since Claude Code 2.1.285 a subagent usually ends on its `SubagentHandback` tool's `tool_result`
  (flagged `toolEndsTurn`) with no terminal assistant row, so that result is an exit too (#440;
  283 such endings in 3,643 transcripts, all 2.1.285). 2.1.271-2.1.284 also call it but follow
  with a terminal `end_turn`, counted once. The exit is the result, not the `tool_use`: the report
  is delivered only then.
- Only a new user prompt row re-opens a finished subagent: not assistant, `attachment` or
  `queueTranscriptOnly` rows. `isMeta` rows do (1525 of 1526 post-exit ones were followed by
  assistant work).
- A `queueTranscriptOnly` user row (a `<task-notification>` written after an end of turn) starts
  no turn (0 of 55 did) and is not a work signal (#440).
- A local slash command (`/context`, `/model`) is not a turn (#463): its `system`/`local_command`
  rows and the `isMeta` output row start nothing, so the harness stays `waiting` and mail keeps
  flowing. `LocalCommandTracker` decides by position, because peer and subagent hand-back messages
  are `isMeta` too and do start turns.
- Claude Code 2.1.312-2.1.333 records `/login`, `/mcp`, `/exit` as plain user rows only (`isMeta`
  `<local-command-caveat>`, `<command-name>`, `<local-command-stdout>`) (#831): the invocation
  right after the caveat is output unless `origin.kind` is `"human"`; a `<command-name>` row with
  no caveat before it starts a turn.

## Background tasks (`claude::background`, #444, #445)

- A `Bash`/`PowerShell` `run_in_background` command, an auto-backgrounded one or a `Monitor` is a
  task, not a subagent.
- Live = starts, minus terminal `<task-notification>`s from any carrier (`queue-operation`
  enqueue, user-row delivery, `queued_command` attachment; deduped per id), minus `TaskStop`
  results (they write no notification), minus Monitors past their deadline.
- The Monitor expiry has no status tag: it is recognised only by its event text, pinned in
  fixtures. An unrecognised status reads as ended.
- Order-independent: a subagent's start lands in its own file, its terminal enqueue in the main
  file.
- A task-notification user row is `UserPrompt { task_notification: true }`: it moves the phase to
  running but is not a human submit. Evidence: `docs/background-task-recon.md`.
