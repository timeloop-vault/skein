# Structured harness front-end (ACP) and A2A on skeind — recon (#935)

Issue #935 asks two things. Can Skein drive a harness through Zed's
**Agent Client Protocol** (ACP) and render it with one UI, where today
it shows each tool's own TUI in a PTY? And where does **A2A** (Agent2Agent,
v1.0) sit beside remote hosts (#585) and the daemon-to-daemon link
(#586)? This recon answers the issue's seven questions from two spikes,
source reading and upstream docs. Nothing here is production code.

"ACP" in this doc always means Zed's Agent Client Protocol. IBM's Agent
Communication Protocol is a different protocol that merged into A2A.

**Summary**

- **ACP for Claude Code: go, as an opt-in second front-end.** A small
  client drove the adapter through edits, shell, permission prompts,
  subagents, a background task, a client-supplied MCP server, slash
  commands, cancel and reload. All of it worked on Windows under the
  existing `claude` login.
- **ACP does not replace Skein's own telemetry.** It has no idle signal,
  no background-task signal and no cost amounts. But the adapter writes
  the same transcript file the PTY path does, so the JSONL tail can stay
  the phase authority. The recommended shape is a hybrid: ACP for
  rendering, prompting and permission answers; the transcript for phase,
  deferral, background tasks and cost.
- **Little is lost.** Skein's plugin folder loads through the adapter,
  MCP servers can be passed per session, user skills and custom commands
  show up, and a session started over ACP resumes in the plain CLI.
  What is lost is the TUI itself, and anything only the TUI draws.
- **Every candidate kind has an ACP surface on paper.** Only Claude Code
  was fully run here. opencode ran two prompts and a reload. The rest
  are docs-only. See the verdict table in Q2.
- **ACP's vocabulary fits the feed, not the phase.** Use it as the
  normalized shape for what a harness *did* (messages, tool calls,
  diffs, plans, permission requests). Keep `PhaseMachine` as the
  authority for what a harness *is doing*.
- **A2A: an opt-in edge gateway on skeind, after #585. Not the
  daemon-to-daemon link.** The spike exposed the ACP session as an A2A
  agent and drove it end to end. Multi-turn, reattach and cancel map
  cleanly. Tool calls, diffs and permission options do not: A2A has no
  vocabulary for them.
- **Whether an A2A peer may answer a permission prompt is left open.**
  The mapping to A2A `input-required` works mechanically. It conflicts
  with #587, which says a person answers approvals. Q5 sets out both
  sides; the gateway design decides.
- **Billing rule.** A Claude plan login covers the user's own use, on
  their own machine or their own remote host. Anything that serves other
  people or their agents needs those people's own credentials or an API
  key. An A2A-exposed room on a plan login is for the user's own agents
  only.

## Method and evidence legend

- One Windows 11 machine, 2026-12-11. Node 22.17.1, Claude Code 2.1.345
  installed and logged in with a Claude plan, opencode 2.5.1.
- **Spike 1** is a standalone ACP client (plain Node) that spawns the
  Claude Code adapter over stdio and logs every JSON-RPC message in both
  directions. Versions: `@agentclientprotocol/claude-agent-acp` 0.117.0,
  `@agentclientprotocol/sdk` 2.14.0, Claude Agent SDK 0.3.341, wire
  protocol version 1. Model: Haiku. The client advertised no `fs` or
  `terminal` capability, so the adapter used its own tools.
- **Spike 2** is an A2A v1.0 server that wraps that ACP session, plus a
  separate driver process using the A2A client. Versions: `@a2a-js/sdk`
  1.3.0, HTTP+JSON binding, bound to 127.0.0.1 with a static bearer
  token.
- The spike code is under `spike/935/`. See "The spikes" at the end.
- The sandbox the agent worked in was a plain folder, not a git repo.

Every claim carries one of these marks:

- **[run]** — observed in a run on the versions above.
- **[src]** — read in the adapter's or an SDK's source, not run.
- **[docs]** — upstream docs, schemas, registries or release notes only.

## The layers

Figure 1 shows where each protocol would sit. Solid lines exist today.
Dashed lines are what this recon proposes.

```mermaid
flowchart LR
    UI["Skein app, later mobile"]
    D["skeind"]
    TUI["Harness TUI in a PTY"]
    AD["ACP adapter or native ACP agent"]
    TR["Transcript and hooks"]
    PEER["Another skeind"]
    EXT["External agent"]

    UI -- "1 skein-proto" --> D
    D -- "2 PTY, today" --> TUI
    D -. "3 ACP over stdio, proposed" .-> AD
    TR -- "4 phase, cost, background work" --> D
    D -. "5 skein-proto link, #586" .-> PEER
    EXT -. "6 A2A gateway, proposed" .-> D
```

Caption: one protocol per boundary. skein-proto towards Skein's own
clients and peers, PTY or ACP towards a harness, A2A only towards
agents outside Skein. Renders sections Q1, Q3, Q4 and Q5 of this doc
and the designs in #585 and #586; non-normative, the text is
authoritative.

1. The app talks to skeind over skein-proto. Unchanged.
2. Today every tool harness is a PTY. This stays, as the fallback and
   the escape hatch.
3. A harness in structured mode is an ACP agent on stdio next to the
   daemon. skeind is the ACP client.
4. The transcript tail and the hooks keep feeding the phase machine in
   both modes.
5. Daemon-to-daemon traffic (#586) stays on skein-proto.
6. An external agent reaches a room only through an opt-in A2A gateway
   in skeind, which turns a message into mail for the room's lead
   harness.

## Q1. Claude Code over ACP

### What the adapter is

- The package is `@agentclientprotocol/claude-agent-acp`. The older
  names `@zed-industries/claude-code-acp` and
  `@zed-industries/claude-agent-acp` are deprecated in its favour
  [docs].
- It is built on the Claude Agent SDK and ships near-daily releases
  [docs]. It serves protocol v1 (stable) and a v2 preview; `auto`
  negotiated v1 with a v1 client [run]. That is the wire
  `protocolVersion`. The schema release number quoted in Q2 (v1.37.0)
  is a separate counter for the same v1 protocol [docs].
- With the user's own settings loaded, a new session's first message
  chunk was a "Remote Control connected" notice with a link to the
  session [run]. A structured view, and anything that forwards the
  reply text (Q5), has to expect such notices in the message stream.
- It ran its **own bundled** Claude Code binary, not the installed
  2.1.345 [run]. `CLAUDE_CODE_EXECUTABLE` can point it at an installed
  `claude`, which must be 2.1.328 or newer [docs]. Not tried.
  (Tested in #937, 2026-12-11: pointing it at the installed `claude.exe`
  on Windows works. An npm `.cmd` shim for `claude` was not tried.)
- It reused the existing login. `authMethods` came back empty,
  `session/new` worked with no `authenticate` call and no API key in
  the environment, and the adapter reported an authenticated plan
  [run]. Its auth status messages contain the account email [run], so
  raw protocol logs are private data.

### Event coverage against today's baseline

Today's baseline is the PTY plus the JSONL tail plus hooks: the
`ClaudeEvent` stream, the `harness_actions` rows and the phase machine.

| What Skein needs | Today | Over ACP |
|---|---|---|
| Turn started / ended | JSONL rows; `AwaitingPrompt` | `session/prompt` call and its `stopReason` (`end_turn`, `cancelled`) [run] |
| Assistant text | not captured as text; the TUI shows it | `agent_message_chunk`, 66 in the run [run] |
| Tool calls | `ToolUseStart` / `ToolUseResult`, `tool_call` rows | `tool_call` + `tool_call_update` with `kind` (read, edit, execute, search, think, other) and status [run] |
| Diffs | `patch` rows from Edit/Write input | `diff` content with path, old and new text. It arrives with the permission request, before the edit runs [run] |
| Permission opened | `PermissionRequest` hook from the #215 plugin | `session/request_permission` with the tool call, its content and the options [run] |
| Permission answered | inferred from a keystroke or the next tool result | Skein answers it itself, so it knows [run] |
| Plan / todos | `plan_change` rows | `plan` update exists [docs]; none seen in the run |
| Model and tokens | `api_usage` rows per response | `usage_update` (used / size) during a turn, and token counts on the prompt response [run] |
| Cost | `cost_state` rows | **none**: no amount or currency anywhere in the log [run] |
| Subagent start / end | sidecar transcripts, `SubagentStart` / `SubagentEnd` | two shapes, see below [run] |
| Background task start / end | `BackgroundStart` / `BackgroundEnd` from transcript rows | **none** [run] |
| "Idle, your turn" | the deferral rules (#277, #446) | **none**: see "No idle signal" [run] |
| CLI version | `CliVersion` | agent info at `initialize` [run] |

Other observations:

- **The default permission mode was `auto`.** The client had to call
  `session/set_mode` with `default` to get prompts at all. Modes
  offered: default, acceptEdits, plan, auto, bypassPermissions [run].
  A session reopened with `session/load` reported the mode the client
  had set earlier, not `auto` [run].
- **Read-only shell commands asked nothing.** `git status` and
  `node --version` ran with no permission request. A background shell
  command and an MCP tool did ask [run].
- **Permission options** were allow once, allow always ("allow all
  edits during this session") and reject once for Write and Edit
  [run]. Two shell-command requests offered only allow once and reject
  once [run]. The option set varies per request, so a client renders
  what it is given.
- **Cancel works.** `session/cancel` mid-turn gave `stopReason:
  "cancelled"` and marked the running tool call failed [run].
- **Model and mode are settable** through `session/set_config_option`
  and `session/set_mode`; effort and fast mode are listed as options
  too [run].

### Subagents

The protocol has a `subagents` client capability. The SDK marks it
unstable [src]. The adapter behaves differently with and without it.

- **Without it (the stable path).** The delegation is one `tool_call`
  of kind `think` titled "Task". The subagent's own tool calls arrive on
  the **parent** session id, each tagged with
  `_meta.claudeCode.parentToolUseId`, the id of that Agent call [run].
  A subagent's permission request also carries the parent session id
  and the same `parentToolUseId`, and nothing else that names the
  subagent [run].
- **With it.** The Agent call is replaced by a child session. A
  `subagent_update` announces it with a title, the agent type and a
  state. The launch prompt and the result are `session_message`s. The
  child's tool calls and its permission request carry the **child**
  session id [run]. The state went `running` → `requires_action` →
  `running` → `idle` around a permission answer that was held for five
  seconds [run].
- In the capability mode the parent's `session/prompt` returned
  `end_turn` while the child was still running, and the child's events
  kept arriving afterwards [run].

Both shapes are enough to keep #276's rule: a permission dialog is tied
to the subagent that opened it. The `parentToolUseId` shape is the one
to build on, because it needs nothing unstable.

### No idle signal, no background-task signal

This is the main gap.

- A background shell command was started and the turn ended with
  `end_turn`. About nine seconds later, with no prompt from the client,
  the adapter began a new turn by itself: a `Read` of the task output,
  then an assistant message that the command had finished. There was no
  `session/prompt` response for that turn and no marker that it ended
  [run].
- Nothing in the stream said a background task was running, or that it
  ended [run].
- Both are open upstream: adapter issues #864 (updates after the prompt
  resolved, no session-level idle signal) and #1285 (no signal that
  background tasks still run) [docs].

So ACP alone cannot answer "is it my turn?". That is the question the
deferral rules for subagents and background tasks exist to answer.

### The transcript is the same file

- After the ACP run, a transcript named after the ACP session id
  existed under the usual Claude projects folder for the sandbox path,
  with a `subagents/` folder of `agent-*.jsonl` files and their
  `.meta.json` sidecars beside it [run; checked by listing the folder,
  not captured in the spike logs].
- `claude -p --resume <that id>`, run with the installed CLI, accepted
  the session and answered [run; a manual command, not captured in the
  spike logs or scripts].
- `session/load` in a fresh adapter process replayed the history
  (user chunks, agent chunks, tool calls with diffs). `session/resume`
  returned without replay. `session/list` listed the sessions [run].

That gives two results. Resume by session id works across ACP and PTY
modes in the ACP → CLI direction [run]; the CLI → ACP direction is
expected from the adapter passing the id to the SDK's `resume` [src]
but was not run. (Tested in #937, 2026-12-11: CLI → ACP works too, on
the same transcript file, and the file survives going back to the CLI.)
And Skein's existing transcript tail has the same file
to read in ACP mode. That the tail parses an adapter-written transcript
unchanged was **not** tested; the adapter's bundled Claude Code is a
different build from the installed one. (Tested in #937, 2026-12-11,
adapter 0.117.0 with the installed Claude Code 2.1.345: the existing
tail parses adapter-written transcripts unchanged.)

### What is lost, and what is not

| Thing | Verdict |
|---|---|
| Plugins via `--plugin-dir` (#215) | **Kept.** Passing Skein's plugin folder as `plugins: [{type: "local", path}]` in `_meta.claudeCode.options` on `session/new` was accepted. `skein:skein-review` and `skein:skein-mail` appeared in the command list [run]. The option path is adapter-specific, not ACP [src]. |
| The plugin's permission hook | **Still fires.** With the plugin loaded, one dialog produced both the ACP `session/request_permission` and the hook's POST to `/api/harness/permission` [run]. Structured mode must use one of them, or the phase machine hears each dialog twice. |
| MCP injection (#215) | **Kept, and simpler.** A stdio MCP server passed in `session/new` `mcpServers` connected and its tool ran [run]. http and sse are advertised too [run]. The plugin's own `.mcp.json` server also tried to connect [run]. |
| Slash commands | **Mostly kept.** 61 commands were advertised, including user plugins and skills. `/context` returned its table as message text [run]. Commands that draw TUI screens are untested. |
| User settings, hooks, skills | **Kept.** The adapter loads the user, project and local setting sources [src]; user skills showed in the command list [run]. |
| The nudge seam (#238, #733) | **Changes shape.** There is no PTY to paste into. A nudge becomes a `session/prompt`. The adapter advertises prompt queueing and steering [run], untested here. The send gate's bracketed-paste check does not apply. |
| The Skein status line (#900 plan usage) | **Unknown.** Not tested. The adapter emits its own quota updates [run]. |
| Agent selection (`--agent`) | **Unknown.** Not tested. (Tested in #937, 2026-12-11, adapter 0.117.0 with the installed Claude Code 2.1.345: **kept.** `_meta.claudeCode.options.agent` on `session/new` and `session/resume` ran the session as the agent, combined with the plugin option, and a permission dialog still arrived under it. An unknown name is silent on the adapter side, so skeind checks the reported agent and fails the start. A plugin-provided agent name was not run.) |
| The TUI itself | **Lost.** Anything only the TUI renders is gone in structured mode. |

### Verdict for Claude Code

Go, as an opt-in mode per harness, built as a hybrid: ACP for the
conversation and permission answers, the transcript tail for phase,
deferral, background work and cost. Three risks to carry:

- **Churn.** The adapter releases almost daily, the subagent capability
  is unstable and a v2 protocol is in beta [docs]. Pin a version.
- **Two Claude Code builds.** The adapter bundles its own binary [run].
  Point it at the installed one, or accept that the PTY and ACP modes
  can run different versions.
- **Distribution.** Skein would have to find or ship the adapter. Its
  standalone Windows binary is unsigned [docs].

## Q2. Coverage across kinds

Only the first row was fully run, and the second partly. "ACP surface"
facts for the others
come from each tool's own docs or registry entries, read 2026-12-11.

| Kind | ACP surface | Evidence | Verdict |
|---|---|---|---|
| claude | adapter, `@agentclientprotocol/claude-agent-acp` 0.117.0 | full session [run] | **Go**, opt-in, hybrid with the transcript tail (Q1) |
| opencode | native, `opencode acp` | two prompts and a reload on 2.5.1, on a free hosted model [run]; see the note below the table | **Go for rendering, with gaps.** No diff content and no permission prompt were seen. Skein already gets exact permission ids from opencode's SSE; ACP would add the shared UI |
| remote (ssh + tmux) | none by design | Skein's own kind | **No-go now.** PTY only. Revisit under #585, where a daemon sits next to the harness and could run ACP there |
| shell | none | not an agent | **Not applicable.** PTY only |
| Hermes | native, `hermes acp` | permission, cancel, load and resume ran on 0.21.7 in the Hermes recon (#621) [run, earlier]; not re-run here: `hermes acp --check` on this machine's research install stopped with a missing dependency environment before any handshake [run]; upstream is now 1.0.2 [docs] | **Candidate, second, once a structured view exists.** See the note below the table |
| grok | native, `grok agent stdio` | docs give almost no detail [docs]; the grok recon found it ACP-first with `x.ai/*` extensions [src, earlier] | **If the kind is added, add it ACP-first** |
| Codex | adapter, `@agentclientprotocol/codex-acp` 2.13.0 | [docs] | **If the kind is added, ACP-only is plausible.** Not run |
| Gemini | native, `gemini --acp` | [docs]; the product was replaced by another CLI for some users in 2026 [docs] | **Hold.** Product future unclear |
| gh-copilot (today a stub) | native, `copilot --acp`, labelled public preview | [docs] | **Candidate** for making the stub real. Not run |

Stability, as labelled upstream: only Copilot's docs carry a label
("public preview"). The others label nothing for ACP as a whole [docs].
ACP's own stable schema was at v1.37.0 on 2026-12-09, with a v2 beta
alongside [docs].

On opencode, from the run:

- `initialize` gave protocol version 1 and one auth method,
  `opencode-login`. No login was asked for [run].
- The model was set per session with `session/set_config_option`
  (`model`), leaving opencode's own config alone [run]. The first
  attempt, on the configured local model, failed with a connection
  error because that model was not running [run].
- A file write and a shell command came as `tool_call` /
  `tool_call_update` with kinds `edit` and `execute`. Their content was
  plain text only: **no `diff` and no `terminal` content**. The edit
  carried the path and the new file text in `rawInput` [run].
- **No permission request arrived.** The default mode, `build`, ran
  both tools without asking. The `mode` option lists opencode's agents
  (`build`, `plan`, and the user's own), not permission modes [run].
  How opencode asks over ACP in a stricter setup was not tested.
- `usage_update` carried `cost` with an amount and currency, which the
  Claude adapter did not [run].
- `session/load` in a new process replayed the history and kept the
  session's model choice [run].
- No subagent or `_meta` fields were seen [run]; no subagent was
  requested.

On Hermes: the Hermes recon chose `hermes --tui` in a PTY and parked
ACP "for a later epic if a chat UI ever exists", because ACP made
Hermes a non-PTY kind with no nudge seam and no UI to show it in. This
recon does not overturn that. A structured view is that chat UI, so
Hermes becomes a candidate when it exists, and not before. Whether ACP
would then replace Hermes's hooks and screen reading is an open design
point for that work; nothing here tested it.

No candidate is PTY-only any more. That is the strongest argument for
the structured path: a new kind could be added once, against one
protocol.

## Q3. One UI

**Minimum set to beat the PTY for daily driving.** These are the
messages the Claude Code run actually produced, plus two it did not:

1. `agent_message_chunk`, rendered as Markdown with real links.
2. `agent_thought_chunk`, collapsed by default (not seen in the run).
3. `tool_call` and `tool_call_update`, with `content`, `diff` and
   terminal output. Nested calls group under their `parentToolUseId`.
4. `session/request_permission`, as buttons built from its options.
5. `plan`, feeding the existing Plan card (not seen in the run).
6. A prompt box with cancel, driven by `stopReason`.
7. `available_commands_update`, for slash-command completion.
8. `usage_update`, for the context meter.
9. Mode and model pickers from `session/set_mode` and the config
   options.
10. `user_message_chunk`, so a reloaded session shows its history.

Items 3, 5 and 8 overlap what Live Context already renders from
`harness_actions` rows.

**PTY view beside it, or switch?** Switch per harness, one mode at a
time. The same session id opens in either mode [run], so "open in
terminal" can be a restart of that harness in PTY mode on the same
conversation, the way a post-exit shell is a launch mode today. Running
both front-ends on one live session at once was not tested and is not
proposed.

## Q4. Normalized event model

Partly.

- **Yes for what a harness did.** ACP's `tool_call` /
  `tool_call_update` with kinds and diff content, `plan`, message
  chunks and the permission request are a ready-made shape for the feed
  and for a structured view. The existing JSONL and SSE action
  extractors could emit that shape. The grok recon reached the same
  conclusion (#116).
- **No for phase.** ACP has no idle, no background task and no "still
  delegating" (Q1). Skein's rules for those came from measured
  transcripts and have no ACP equivalent. `PhaseMachine` stays the
  authority and ACP becomes one more translator into it, beside the
  Claude, opencode and Hermes ones.
- **Partly for #319's session seam.** #319 wants each kind's current
  session and its old → new transitions. ACP gives a session id at
  `session/new` and has `session/load`, `session/resume` and
  `session/list` [run]. Whether a client can choose the id up front, as
  Skein does with `--session-id`, was not tested.
- **Extensions limit it.** Claude's subagent link lives in
  `_meta.claudeCode`, grok's controls in `x.ai/*`. A shared shape still
  needs per-kind code for those.

Recommendation: define the normalized type when the structured view is
built, named after ACP's updates, and move the existing extractors onto
it one at a time. Do not do it as a refactor on its own; #319 is parked
until a third kind needs it, and that still holds.

## Q5. A2A surface on skeind

### What the spike showed

An A2A server wrapped the ACP session: one A2A `contextId` per ACP
session, one task per prompt turn, a permission request as
`INPUT_REQUIRED`.

| Scenario | Result |
|---|---|
| Agent card and auth | The card is public. A missing or wrong token got 401 [run] |
| Edit with a permission prompt | WORKING → INPUT_REQUIRED → answer on the same task → COMPLETED; the file was written [run] |
| Second turn, same context | New task id, and the agent remembered the first turn [run] |
| Deny | The tool call failed and the task still ended COMPLETED with an explanation. A denial is not a failed task [run] |
| Reattach | After dropping the stream, `GetTask` said WORKING and `SubscribeToTask` sent a snapshot, then live events to COMPLETED [run] |
| Cancel | `CancelTask` → ACP `session/cancel` → CANCELED [run] |
| A second message while a task runs | The spike server rejected it. A follow-up addressed to the running task id broke the original stream in the SDK [run] |
| Non-streaming send | Blocks and returns a completed Task [run] |

How each ACP concept mapped:

- **Clean:** multi-turn (context = session), one task per turn, reply
  text as an artifact, cancel, reattach.
- **Only as free-form data parts:** tool calls, diffs, the permission
  options and the answer. A2A has no vocabulary for them [docs], so the
  spike invented shapes. A generic A2A client at a permission prompt
  sees the state and a sentence of text. It gets nothing it can render
  as buttons, and it can answer only by hand-building the spike's own
  data part [run].
- **Does not map:** a turn the agent starts by itself (Q1). Without
  push notifications A2A has no way to hand a client a task it did not
  ask for [docs].

The JS SDK does implement v1.0 on the wire (operation paths, state
names, flat parts) [run]. It had rough edges: `INPUT_REQUIRED` ends the
stream, so each answer opens a new one; and its Agent Card output
leaked an internal field name into the security scheme [run].

### Recommendation

**Expose the room, addressed to its lead harness.** That is the rule
the mailbox already has: mail to a room id goes to the first harness in
room order that can read mail. One Agent Card per exposed room. Harness
ids stay internal.

**Make it a gateway onto the mailbox, not a second way into the PTY.**
An inbound A2A message becomes mail to the lead harness and goes out
through the daemon's existing delivery gate. The task completes with
the harness's reply at its next end of turn. This reuses the rate caps,
the unread caps and the `mail` tool group switch. It also means A2A
works for PTY harnesses; it does not depend on ACP.

**Permission prompts over A2A: open, for the gateway design to
decide.** The spike mapped a permission prompt to `INPUT_REQUIRED` and
an A2A client answered it [run]. Whether the product should allow that
is a policy choice with two defensible answers:

- *Never.* #587 is explicit that a person answers approvals, and the
  agent API has no approve verb. A room waiting on a permission dialog
  would show an A2A client a task that is still working, with a status
  message saying it waits for its operator. An agent that can approve
  another agent's tool calls removes the one human gate in the loop.
- *Allowed for the user's own agents.* A peer holding a specially
  scoped token could answer. This is what makes an unattended
  agent-to-agent workflow possible at all, and it is the mapping #935
  proposes. It weakens #587's rule and would need that issue's
  agreement, plus a way to show the user afterwards who approved what.

Either way, a generic A2A client cannot answer well: the options are
not part of A2A, so it sees a sentence of text (see the mapping above).

`INPUT_REQUIRED` also fits a harness that asks a real question. Today
the phase view carries only a boolean `question` flag, not the
question's text, so the gateway would need that text from somewhere
(the transcript, or ACP in structured mode) before this can be built.

**Never expose sign-off, room verbs or review.** Same line #586 draws
for the peer credential.

**Auth.** A2A's card supports HTTP bearer, API key, OAuth2, OpenID
Connect and mutual TLS [docs]. Use bearer tokens from #585's
device-token machinery (issue, list, revoke), as a separate token kind
scoped to "send a message to this room, read my own tasks". A device
token must not double as an A2A token: a device can do everything, an
A2A peer almost nothing.

**Agent Card.** Name and description chosen by the user when they
expose the room, never the room name, branch or path by default. One
skill. Streaming on, push notifications off. The public card says only
that auth is required.

**Off by default, per room.** Exposing a room is the user's decision,
like opening a harness.

### A2A for the daemon-to-daemon link?

No. Keep skein-proto for #586.

- #586 needs daemon-qualified room ids, store-and-forward mail
  delivered once, forwarded room verbs that fail fast, and aggregated
  listings. None of that is in A2A [docs]; all of it would be
  extensions.
- Both ends of that link are skeind. A standard buys nothing when
  nobody else implements the other side.
- #586 reuses #585's transport and tokens by treating the local daemon
  as one more device. A2A would be a second transport and a second auth
  path for the same peers.

### Order

A2A needs a network listener and revocable tokens, which is #585. It is
independent of #586 and of ACP. It should not land before #587, so
that whichever answer the approvals question gets, there is a real
approval record behind it.

## Q6. Outbound A2A

A harness that wants to call an external A2A agent needs an MCP tool
that speaks A2A.

- **Stock bridges exist but are weak.** The MCP-to-A2A bridges found
  are mostly stale and from the 0.2–0.3 era; the Claude Code bridges
  are small projects [docs, repo metadata only]. Two projects under the
  official A2A organisation were seen and not inspected.
- **Recommendation: build nothing now.** A user who wants outbound A2A
  can add a bridge as an ordinary MCP server in their own config. Skein
  passes user MCP config through untouched.
- **If demand appears,** the natural home is a tool group on Skein's
  own MCP server: one verb to message a configured A2A agent. skeind
  would hold the credentials, apply rate caps and attribute the call to
  a harness, as it does for mail. That waits for the inbound gateway;
  the two share the A2A client code.

## Q7. Billing and terms

Read from the official pages on 2026-12-11. Quotes are from those pages.

- **Plan sign-in still covers SDK use.** "when you're signed in with
  your Claude plan, the Claude Agent SDK and `claude -p` still draw
  from your subscription limits." The separate Agent SDK credit planned
  for 2026-06-15 was paused: "We've paused the previously-announced
  changes to Claude Agent SDK usage." (support article "Use the Claude
  Agent SDK with your plan", dated 2026-10-30) [docs]
- **Limits assume one person.** "Advertised usage limits for Pro, Max,
  and Ultra plans assume ordinary, individual usage of Claude Code and
  the Agent SDK." (Claude Code legal and compliance page) [docs]
- **A product may not offer Claude login or route others through a
  plan.** "Anthropic does not permit third-party developers to offer
  Claude.ai login into their own applications, or to route requests
  through Free, Pro, Max, or Ultra plan credentials on behalf of their
  users." And developers "may not collect, store, or intermediate
  Claude.ai credentials or session tokens". (same page) [docs]
- **A host may run the unmodified binary under the user's own
  sign-in.** The page says its rules do not "prevent an end user from
  signing in to the unmodified Claude Code binary with their own Claude
  subscription, including where a platform hosts Claude Code." Each end
  user "must authenticate with their own Anthropic API key, Claude
  subscription plan credentials, or 3P inference provider credential".
  [docs]
- **No sharing.** "You may not share your Account login information,
  Anthropic API key, or Account credentials with anyone else". The
  Consumer Terms also bar automated access "Except when you are
  accessing our Services via an Anthropic API Key or where we otherwise
  explicitly permit it". [docs]

The spike matched the first point: the adapter ran under the existing
plan login with no key [run].

**The rule for Skein**, which is this recon's reading and not a quote:

| Case | Rule |
|---|---|
| Own machine, own login | Allowed, PTY or ACP. Skein starts the user's own `claude` or the adapter under the user's existing sign-in. Skein never shows a Claude sign-in of its own and never stores a Claude credential. |
| Remote host the same user owns (#585) | Allowed on the same terms: the user signs in on that host with the unmodified binary. Heavy always-on automation under a plan is a grey area; no page addresses it beyond the API-key carve-out for scripts. |
| A room shared with, or exposed to, other people or their agents (A2A) | Not on a plan login. Each person uses their own credentials, or the room runs on an API key or a cloud provider credential. Whether a host may pay with its own key for other people's use is not settled between the two official pages; ask Anthropic before building that. |
| An A2A-exposed room on a plan login | Only for the user's own agents. The expose switch must say so. |

This agrees with #575's standing non-goal: no multi-user shared rooms.
Recheck these pages before any of this is built. Two of them carry no
"last updated" date.

## Recommendation

1. **Build a structured mode for the claude kind**, opt-in per harness,
   as the hybrid in Q1. Start in the daemon with no new UI: run the
   adapter, translate into the phase machine and the action rows,
   answer permission through the existing permission phase.
2. **Design the structured view** as its own piece, from the list in
   Q3.
3. **Test opencode's permission prompts over ACP** before deciding
   its row.
4. **Leave the PTY path as it is.** It remains the default and the only
   path for shell and remote.
5. **Park A2A behind #585 and #587** as an opt-in gateway onto the
   mailbox. Keep skein-proto for #586.
6. **Build nothing for outbound A2A.**

## Follow-up issues

Filed on 2026-12-11 after the maintainer read this recon. What #937
built is described in [structured-mode.md](structured-mode.md).

- **#937: Structured mode for the claude kind, daemon side.** An ACP client
  in skeind, a launch mode on the harness record, the adapter located
  and version-pinned, permission mode set explicitly, the plugin folder
  and MCP servers passed at `session/new`, one permission signal not
  two, phase still from the transcript tail. Includes the test Q1 left
  open: does the tail parse an adapter-written transcript unchanged.
- **#938: Structured view.** The UI for Q3's list, prototyped in a design
  harness first. Includes "open in terminal" as a mode switch.
- **#939: Normalized harness update type.** The shape from Q4, introduced
  with the structured mode and adopted by the existing extractors one
  at a time. Feeds #319.
- **#940: opencode over ACP: close the gaps.** How it asks for permission
  over ACP in a stricter mode, whether diffs can be had, and subagents;
  then a go or no-go.
- **#941: A2A gateway on skeind: design.** Q5's recommendation as a design
  doc, blocked on #585 and #587.

## The spikes

The spike code is throwaway research code. It is kept beside this doc,
under `spike/935/`, so the runs can be repeated; it is not product
code, nothing builds or tests it, and it can be deleted once the
follow-up work has what it needs. The raw logs behind the [run] marks
were never committed, because they contain account data.

- `acp-client/` — the ACP client. `client.mjs run` drives the main
  session (edit, shell, subagent, background task, MCP tool, slash
  command, cancel); `client.mjs sub` repeats the subagent turn with the
  `subagents` capability; `client.mjs reopen <session id>` tests load
  and resume. `followup.mjs` holds the later checks: `1A` and `1B`
  (subagent permission), `2` (Skein's plugin folder, needs
  `SKEIN_PLUGIN_DIR`), `3` and `3load <session id>` (opencode; set
  `SPIKE_OC_MODEL` to pick its model). `analyze.mjs` counts message
  types in a log.
- `a2a/` — `server.mjs` (the A2A server over the ACP session),
  `driver.mjs` (the A2A client) and `run.mjs`, which starts both and
  runs scenarios `a` to `h`.

To rerun: Node 20 or newer, a logged-in Claude Code, `npm install` in
each folder, then the commands above. It spends the user's own Claude
plan quota. Do not set `ANTHROPIC_API_KEY`. The logs it writes contain
the account email and local paths; do not share them.
