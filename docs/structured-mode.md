# Structured mode for Claude harnesses (#937)

A Claude harness can run in a second mode, **structured**: skeind talks to
Claude Code through the Agent Client Protocol (ACP) instead of through a
terminal. This doc says what the mode is, how to turn it on, how it works,
and what it cannot do yet.

It is **experimental and opt-in**. A harness is a PTY harness unless its
record says otherwise, and the PTY path is unchanged. There is no UI for
the mode yet (#938), so today it is driven through the daemon's requests.
The background is the recon in
[structured-harness-recon.md](structured-harness-recon.md).

## What it is

- A harness record has an optional `frontEnd`: absent or `pty` means a PTY,
  `structured` means a session with the adapter. Only the `claude` kind can
  be structured.
- In structured mode skeind starts the adapter
  `@agentclientprotocol/claude-agent-acp` as a child process and speaks ACP
  to it over stdio. The adapter runs the installed `claude`.
- Everything else stays as it is for a PTY Claude harness: the same room,
  the same record, the same phase machine, the same transcript tail, the
  same Skein plugin and review tools, the same prompt delivery.

## Prerequisites

Skein never installs the adapter; you do. It speaks to one version only
(`PINNED_ADAPTER_VERSION` in `crates/skein-daemon/src/structured/adapter.rs`):

    npm install -g @agentclientprotocol/claude-agent-acp@0.117.0

- Node 22 or newer.
- Claude Code installed and logged in. The adapter is pointed at the
  `claude` that a PTY harness would run (`CLAUDE_CODE_EXECUTABLE`), found
  on the same merged `PATH`.
- The command `claude-agent-acp` on the harness `PATH`, or its path in the
  daemon's `settings.json` as `structuredAdapterPath`. It must be an
  absolute path; a relative one is treated as not found. Edit it by hand:
  there is no UI, and saving the settings from the app never changes it. A
  configured path that does not exist is an error, not a fallback to `PATH`.

Before each start skeind runs `claude-agent-acp --version` (10 s limit) and
requires exactly the pinned version. The adapter releases almost daily, so
the pin is exact on purpose.

## Switching a harness

The switch is the room command `setHarnessFrontEnd`, sent through
`rooms_execute` (a `rooms` request, `execute`, with the commands listed).
As sent on the socket:

```json
{"group":"rooms","request":{"type":"execute","clientId":"<client id>","commands":[{"type":"setHarnessFrontEnd","roomId":"<room id>","harnessId":"<harness id>","frontEnd":"structured"}]}}
```

To switch back, send the same request with `"frontEnd":"pty"`. Rules:

- Only a `claude` harness may become structured; any other kind is refused
  with `invalid_front_end`.
- Switching to structured clears the harness's `launch` (a post-exit shell)
  and its `shellClaim`. A structured harness ignores `launch`.
- The field is daemon-owned: a client put or patch of the harness never
  writes it, only this command does. It is part of the structural key, so
  it is saved at once.
- The daemon's two-way reconcile sees the changed record, stops what runs
  and starts the other front end, resuming the same Claude session.

## The two modes

```mermaid
flowchart LR
    subgraph PTY["PTY mode"]
        direction TB
        K1["skeind"] -->|"spawns"| Y1["PTY"]
        Y1 --> C1["claude"]
        C1 -->|"writes"| T1["transcript file"]
        T1 -->|"transcript tail"| K1
        C1 -.->|"plugin hook ping"| K1
        Y1 -.->|"keystrokes, paste"| C1
    end
    subgraph ACP["Structured mode"]
        direction TB
        K2["skeind"] -->|"spawns, stdio"| A2["claude-agent-acp"]
        A2 --> C2["claude"]
        C2 -->|"writes"| T2["transcript file"]
        T2 -->|"transcript tail"| K2
        A2 -->|"ACP: request_permission"| K2
        K2 -.->|"ACP: session/prompt, answers"| A2
    end
```

Caption: one Claude harness in each mode, who spawns what and which
channel reaches skeind. Illustrates the sections "How it works" and "What comes
from where" and the files named in them; non-normative, the text is
authoritative.

### What comes from where

| Thing | PTY mode | Structured mode |
| :-- | :-- | :-- |
| Phase (running, waiting, ...) | transcript tail, plugin hooks | transcript tail; the handshake is the launch signal |
| End-of-turn deferral | transcript tail | transcript tail, the same rules |
| Subagents, background tasks | transcript tail and sidecar files | the same |
| Cost and usage rows | transcript tail | the same |
| Permission dialog opens | plugin `PermissionRequest` hook ping | the ACP `session/request_permission`; the hook ping is ignored |
| Permission dialog answered | a keystroke in the terminal | the `structured` request `permissionAnswer` |
| Prompts and mail | paste plus Enter into the PTY | one ACP `session/prompt` |
| Screen, device queries | the daemon's terminal engine | none: there is no terminal |

## How it works

### Start

The runner (`harness_runner/structured.rs`) starts a session from the
stored record, under the same spawn gate as a PTY spawn. In order:

1. Refuse early when the harness is set to stay stopped, the folder is
   missing or the repo identity does not match, as for a PTY.
2. Probe whether the stored Claude session exists, the same probe a PTY
   `--resume` uses. If it does, the session is resumed; if not, a new one
   is made.
3. Build the environment: what a PTY Claude harness gets (PATH merge, the
   user's extra env, the room identity variables), minus the terminal-only
   variables and the inherited `CLAUDE_CODE_CHILD_SESSION`.
4. Find the adapter, check its version, find `claude`, spawn the adapter.
   At the spawn its environment also gets `CLAUDE_CODE_EXECUTABLE` (the
   `claude` found) and `CLAUDE_AGENT_ACP_PROTOCOL=v1`, and has the `GIT_*`
   variables removed. "claude was not found" is a start failure like a
   missing adapter.
5. ACP handshake, then `session/new` or `session/resume`. Skein's plugin
   folder goes in `_meta.claudeCode.options.plugins` and `mcpServers` is
   empty, so the review and mail tools reach the session through the
   plugin's own `.mcp.json`, as in PTY mode. The record's agent goes in
   `_meta.claudeCode.options.agent` on the same call, and skeind then
   checks the reply (see "Agent selection").
6. Set the permission mode `default` explicitly (`PERMISSION_MODE`). Left
   alone, a new session would default to a mode that asks nothing and a
   resumed one would keep whatever mode its transcript last had.
7. Write the session id back. The adapter chooses the id of a new session;
   skeind records it on the harness the way a PTY spawn does, as a
   field-level edit, only over the value this start read.
8. Attach the Claude transcript tail on that session id and send the launch
   signal.

A start that fails (adapter missing, wrong version, handshake refused) is
logged once with the install hint and the phase reads exited. The
reconcile does not retry it. A change to the record, Restart harness, or a
view asking for the harness starts a new attempt, and each failure logs
once. The message names the pinned version and the install command,
never a local path.

### Agent selection

A PTY Claude harness is started with `--agent`. A structured one has no
argv, so the runner passes `Harness.agent` (blank = none) to the session
(`structured/session.rs`):

- The agent is sent as `_meta.claudeCode.options.agent`, on both
  `session/new` and `session/resume`, beside the plugin option.
- After the session opens, skeind reads the `configOptions` entry with id
  `agent` in the reply. If it reports a different agent as current, the
  start fails with: `The session was not started: agent "<name>" was not
  accepted in structured mode.` If the reply has no agent entry at all, it
  fails closed with: `The session was not started: the adapter did not
  report which agent is active, so agent "<name>" could not be confirmed.`
- The check exists because an unknown agent name is silent on the adapter
  side: without it the session would run as the default agent with no
  error. Here it fails the start loudly, and the failure is handled like
  any other failed start (logged once, phase `exited`, no retry).
- A changed agent on a running harness applies at the next start or
  restart, as in PTY mode.
- Clearing the agent does not drop it from a resumed conversation: the
  session keeps the agent it started with, as the CLI's `--resume` does.
- Run live with a project-level agent and with a user-level one; in both
  the name stored on the record was the name the adapter reported back.

### What the adapter and the tail each give

ACP carries prompts, permission requests and cancel. It does not replace
the transcript tail: the adapter writes the same transcript file Claude
Code writes, and the existing tail reads it unchanged. So the phase
machine, the end-of-turn deferral, subagent and background-task tracking
and the Live Context action rows all still come from the transcript.

### The one permission signal

In PTY mode a dialog is announced by the plugin's hook ping. In structured
mode the same dialog would be announced twice, so skeind treats the ACP
request as the signal and ignores the hook ping for a structured record
(`agent_api/phase_tap.rs`). `structured/permissions.rs` keeps the open
dialogs per harness, oldest first; the phase opens `permission` for the
first, and releases it to `running` (never `waiting`, never a notification)
when the last one is answered. A subagent's dialog is tied to the subagent
through the sidecar `toolUseId`.

### Prompts

Mail, nudges and prompt-library items go through the same one deliverer as
for a PTY. A prompt is still refused while a dialog is open, a question is
open, or the harness is not at a safe stopping point. Only the
terminal-settle and paste-mode rules are skipped for a structured harness
(there is no PTY output); the text goes out as one
`session/prompt` (`prompt_delivery/structured_port.rs`). A file drop is
refused: there is no terminal to insert into.

### Stop, restart, switch

- Stopping a harness closes the adapter's stdin, waits 2 s and then ends
  the process tree.
- Restart harness starts a new session that resumes the same Claude
  session. The adapter ending by itself reads as an exit, like a PTY that
  exited.
- A view that asks for a terminal on a structured harness is refused with
  the code `structured` ("this harness runs in structured mode
  (experimental); it has no terminal"); a client shows that sentence in the
  pane.
- Switching back to `pty` stops the adapter and starts the PTY, which
  resumes the same session.

## The `structured` requests

Three requests in the group `structured` (`PROTO_VERSION` 8). They are not
agent verbs: an agent cannot answer its own dialog, and the agent API has
no route for it. Errors read `<code>: <sentence>`.

`permissions` lists the open dialogs of a harness, oldest first:

```json
{"group":"structured","request":{"type":"permissions","harnessId":"<id>"}}
```

Each entry (`PendingDialog`) has `requestId`, `toolCallId`, `openedAtMs`,
`options` (`optionId`, `name`, `kind`) and, when known, `title`,
`toolName`, `agentId` and `agentType` (the subagent that asked).

`permissionAnswer` answers one dialog. `requestId` is echoed as given:

```json
{"group":"structured","request":{"type":"permissionAnswer","harnessId":"<id>","requestId":0,"outcome":{"outcome":"selected","optionId":"allow"}}}
```

The outcome is `{"outcome":"selected","optionId":"<id>"}` or
`{"outcome":"cancelled"}`. The reply is null.

`cancelTurn` asks the session to stop the current turn:

```json
{"group":"structured","request":{"type":"cancelTurn","harnessId":"<id>"}}
```

Error codes:

- All three requests: `unknown_harness`, `not_structured`.
- `permissionAnswer` only: `unknown_request` (no such pending dialog),
  `invalid_option` (not one the dialog offered).
- `permissionAnswer` and `cancelTurn`: `not_running`, `send_failed`.

An answer that loses a race with another answer, or with the agent
withdrawing the dialog, gets `unknown_request`.

The event `skein://structured-permissions` says that a harness's dialogs
changed: `{"harnessId":"..","roomId":"..","pending":N}`, plus the usual
event seq. It never carries titles or content: those travel only in the
reply to `permissions`.

## Refreshing the pin

When the pin moves, check that the transcript tail still parses what the
new adapter writes. The ignored test `transcript_probe` replays a real
transcript through the tail and the parsers and prints a report:

    SKEIN_TRANSCRIPT_PROBE=<absolute path of the session .jsonl> cargo test -p skein-daemon transcript_probe -- --ignored --nocapture

Optional `SKEIN_TRANSCRIPT_PROBE_CHUNK` and `SKEIN_TRANSCRIPT_PROBE_MAX`
tune the live replay; sidecars are read from the `<sid>/subagents/` folder
beside the file. The report contains the transcript's content, so do not
share it. Then bump `PINNED_ADAPTER_VERSION` and `INSTALL_HINT` in
`structured/adapter.rs`.

## What was checked

On Windows, 2026-12-11, adapter 0.117.0 and the installed Claude Code
2.1.345:

- The existing transcript tail parses adapter-written transcripts
  unchanged, and resume works from the CLI to ACP and back on the same
  transcript file.
- End to end, in an isolated daemon: start from the record; a plain turn; an
  edit with one permission dialog (the phase opened `permission` exactly
  once, from the ACP request, with the hook ping ignored); a subagent
  dialog tied to the subagent id; a background task with the deferral armed
  and the self-woken turn; mail delivered as a prompt at `waiting`; a
  rejected dialog; cancel turn; restart resuming the same session; switch
  back to PTY resuming the same session; a failed start logged once with
  the install hint and not retried.
- Skein's plugin and MCP tools reach the session through the plugin folder
  with `mcpServers: []`.
- With a project-level test agent, a new session and a resumed session both
  ran as that agent. The agent option combined with the plugin option, and
  a permission dialog still arrived under the agent. An unknown agent name
  is silent on the adapter side, which is why skeind checks the reported
  agent.
- `CLAUDE_CODE_EXECUTABLE` pointing at the installed `claude.exe` works.
  The adapter itself was run through its npm `.cmd` shim.

## Limits

- No UI (#938). A dialog can only be answered through the daemon request,
  and the pane shows the refusal text instead of a terminal.
- A mounted pane does not change by itself when a harness is switched to
  structured: it shows the refusal text when it next asks for the terminal
  (UI is #938).
- After a failed start the phase reads `exited`. The reason is in the
  daemon log, and is returned to a view that asks for the harness (how a
  pane shows it was not checked).
- On macOS and Linux, a Claude Code child that outlives an adapter which
  already exited is not signalled on stop; the same limit applies to PTY
  children. On Windows the job object ends the whole tree.
- The adapter was run through its npm `.cmd` shim on Windows. Whether it
  accepts an npm-installed `claude.cmd` shim as the Claude executable is
  untested: the test machine has a native `claude.exe`.
- macOS and Linux were not run.
- The "delegating" display for a background subagent was not exercised live;
  the deferral itself was, with a background task.
- The plan-usage status line is not applied in structured mode.
- A plugin-provided agent name was not run.
- Adapter turns write no `cost-state` and no `turn_duration` rows. The
  per-response usage and per-turn cost rows are present.
- If the transcript shows a tool result or a new prompt while a dialog is
  pending, the phase reads `running` until the next dialog opens it, as in
  PTY mode for a main-session dialog; the dialog stays pending and listed.
- Shipping the adapter (bundle, download or bring your own) is undecided;
  today the user installs it, and the pin is exact.
- Claude only. opencode over ACP is a separate question (#940).

## Where the code is

- `crates/skein-proto/src/rooms.rs` (`FrontEnd`, `Harness.front_end`),
  `room_commands.rs` (`SetHarnessFrontEnd`), `structured.rs` and
  `request/structured.rs` (the wire types and requests).
- `crates/skein-daemon/src/acp/` the ACP client: newline-delimited
  JSON-RPC over any `Read`/`Write`, no process, no harness knowledge.
- `crates/skein-daemon/src/structured/` the adapter (`adapter.rs`), its
  process, the session and its events, and the dialog store
  (`permissions.rs`).
- `crates/skein-daemon/src/harness_runner/structured.rs` and
  `structured_seam.rs` start, stop and restart; `dispatch/structured.rs`
  the three requests; `harness_phase/structured_permission.rs` the phase
  side; `prompt_delivery/structured_port.rs` the prompt port;
  `room_store/commands.rs` the front-end command.
- Issues: #937 (this), #938 (the structured view), #939 (a normalized
  harness update type). Recon:
  [structured-harness-recon.md](structured-harness-recon.md). The agent API
  side: [agent-api.md](agent-api.md).
