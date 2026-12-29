# structured

Structured mode for Claude (#937, experimental, opt-in): no PTY. skeind runs the adapter
`claude-agent-acp` over stdio and speaks ACP to it (`../acp/`, process-free and harness-blind).
Read `docs/structured-mode.md` before changing behaviour: start order, folder trust, update stream,
saved options, requests, limits, refreshing the pin.

Start/stop, saved options and `setConfigOption` are in `../harness_runner/structured*.rs`; the
requests in `../dispatch/structured.rs`.

## Front end

- `Harness.frontEnd` (absent = PTY) is daemon-owned: only the `SetHarnessFrontEnd` room command
  writes it, only for kind `claude` (else `invalid_front_end`). Switching to structured clears
  `launch` and `shellClaim`.

## Traps

- The adapter pin is **exact** (`PINNED_ADAPTER_VERSION`, with `INSTALL_HINT`, in `adapter.rs`).
  Skein never installs it. After moving the pin run the ignored `transcript_probe` test
  (`docs/structured-mode.md`, "Refreshing the pin").
- **The adapter shows no folder-trust question**, so a folder's hooks, env and MCP servers would run
  unasked. Every start, new or resumed, must be refused unless Claude Code's record (`trust.rs`,
  read only, #1094) or Skein's `folder_trust` table (#1120) covers the folder. Skein never writes
  Claude's record. **No agent can answer the question.**
- A folder-trust yes is bound to the report's `token`: if what the folder brings changed, it is
  refused `changed` (#1120, `../harness_runner/structured_trust.rs`). Never accept without that
  compare.
- `brings/` (the trust card's inspection) is read-only, follows no links, never returns env values
  and never logs file content.
- Permission opens from the ACP request only; the plugin's hook ping is ignored. Dialogs are
  answered through the `structured` requests, **never the agent API**.
- A permission request no live session can take is answered `cancelled`, and a failed start ends
  the session at the permission sink, so no dialog outlives it (#1087).
- The adapter stays alive when its Claude Code child dies and starts no other, so
  `probe.rs` and `agent_gone.rs` end the session (`docs/structured-mode.md`, "When the
  agent is gone").
- Nothing writes to the adapter's stdin but the connection's writer thread (`../acp/writer.rs`):
  a prompt can be megabytes and the one prompt deliverer must never block on a pipe. A failed
  write makes the connection mute, and the probe then ends the session, after a short wait so
  that an adapter that is exiting is still reported with its exit code.
- The probe interval is an argument of `StructuredSession::start`. The real launcher
  passes the default; pipe tests get no probe unless they ask.
- `stop()` must never wait on the probe's sleep or reply: a stop or an end wakes it
  through its reply channel.
- `agent_gone.rs` matches message strings read from adapter 0.117.0. Check them again
  when the pin moves.
- A log line about a failed prompt, probe or set-option carries `log_fields` (kind and
  code), never the ACP error's message: it is outside text.
- A structured harness is in `permission` while a permission dialog **or** a question is
  open and is released only when neither is: both stores move the phase through
  `dialog_phase.rs`, never `PhaseService` directly. A permission's marking outranks a
  question's. No transcript row or keystroke ends this `permission`.
- On a turn cancel the adapter withdraws open questions (`$/cancel_request`); Skein still
  closes them itself (a `cancel` reply each), so the store never depends on that arriving.
- A form that is not a question (or is over the question limits) is cancelled at once, with
  a `form_declined` stream item. Question and form text never reach a log or a count event.
- A client knows a question only by the daemon's `q_` id (never reused, not a credential).
  The adapter's request id restarts at 0 each session and never goes on the wire.
- `question_resolved` says `answered`, `declined` or `withdrawn`, never the answer. Closed
  ids outlive the session (64 per harness, nothing else drops them).
- The first answer to a question wins; only one reply per question reaches the adapter.
- The ACP client declares only `elicitation.form` and serves only `session/request_permission` and
  `elicitation/create`; any other agent request gets -32601. A form nothing takes is answered
  `cancel`, never left open.
- Do not advertise `clientCapabilities._meta.jetbrains.air`: it turns a killed turn into
  a success and strips tool names and raw input.
- The permission mode is set to `default` at every start; left alone, a new session asks nothing.
- The ACP client does not replace the transcript tail: phase, deferral, background tasks,
  subagents and action rows still come from the transcript.
- `translate.rs` is the only place that knows `_meta.claudeCode`. It never fails: what it cannot
  parse becomes `unknown`, so nothing is dropped. `stream.rs` owns `seq` and the replay log.
- The adapter chooses a new session's id; it is written back field-level. A resume is
  `session/load`, whose replayed history is bracketed by `skein_history_begin` / `_end` (#946):
  history starts no turn.
- The record's agent goes in `_meta.claudeCode.options.agent`; an unknown name is silent on the
  adapter side, so the start fails unless the reply confirms it.
- Prompts go out as `session/prompt` through the one deliverer
  (`../prompt_delivery/structured_port.rs`). A terminal attach is refused with code `structured`.
