# Structured mode for Claude harnesses (#937)

A Claude harness can run in a second mode, **structured**: skeind talks to
Claude Code through the Agent Client Protocol (ACP) instead of through a
terminal. This doc says what the mode is, how to turn it on, how it works,
and what it cannot do yet.

It is **experimental and opt-in**. A harness is a PTY harness unless its
record says otherwise, and the PTY path is unchanged. A structured harness
has its own view (#938; see "The structured view"), and the mode can also be
driven through the daemon's requests. What the session does is delivered as
a stream of normalized updates (#938, #939; see "Session updates stream"),
which the view renders.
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
  on the same merged `PATH`. On Windows an npm-installed `claude` is a
  `claude.cmd` shim, which the adapter (Node) cannot start; skeind finds the
  native `claude.exe` the shim runs and passes that (#959).
- The command `claude-agent-acp` on the harness `PATH`, or its path in the
  daemon's `settings.json` as `structuredAdapterPath`. It must be an
  absolute path; a relative one is treated as not found. Edit it by hand:
  there is no settings UI for it, and saving the settings from the app never changes it.
  skeind reads the file only at its start: restart skeind after a hand edit. A
  settings save from the app before that restart writes the old value back. A
  configured path that does not exist is an error, not a fallback to `PATH`.
- A folder that Claude Code has been told to trust (see "Folder trust").

Before each start skeind checks the folder's trust, then runs
`claude-agent-acp --version` (10 s limit) and requires exactly the pinned
version. The adapter releases almost daily, so the pin is exact on purpose.

## Switching a harness

The switch is the room command `setHarnessFrontEnd`, sent through
`rooms_execute` (a `rooms` request, `execute`, with the commands listed).
In the app the command palette items "Open in structured view
(experimental)" and "Open in terminal", and the view's header button, send it
(`app/src/useSetFrontEnd.ts`); see "The structured view". As sent on the
socket:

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
  and starts the other front end, resuming the same Claude session. Its
  worker starts nothing before a rooms load has armed it, and logs that once
  at info (`harness runner: start pass skipped, no rooms load has armed the
  worker yet`).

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
        A2 -->|"ACP: request_permission, elicitation/create"| K2
        K2 -.->|"ACP: session/prompt, answers"| A2
        R2["Claude Code's trust record"] -->|"read before start; untrusted: start refused"| K2
    end
```

Caption: one Claude harness in each mode, who spawns what, which channel
reaches skeind, and the trust record that can refuse a structured start. Illustrates the sections
"How it works" and "What comes from where" and the files named in them; non-normative, the text is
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
| Question (`AskUserQuestion`) opens | plugin `PermissionRequest` hook ping | the ACP `elicitation/create` (see "Questions") |
| Question answered | keystrokes in the terminal | the `structured` request `questionAnswer` |
| Prompts and mail | paste plus Enter into the PTY | one ACP `session/prompt` |
| Screen, device queries | the daemon's terminal engine | none: there is no terminal |

## How it works

### Start

The runner (`harness_runner/structured.rs`) starts a session from the
stored record, under the same spawn gate as a PTY spawn. In order:

1. Refuse early when the harness is set to stay stopped, the folder is
   missing or the repo identity does not match, as for a PTY.
2. Probe whether the stored Claude session exists, the same probe a PTY
   `--resume` uses. If the answer is missing, a new session is made. If it
   exists, or the probe cannot tell (unknown), the stored session is loaded.
   Unknown covers a Claude projects folder that cannot be read; a folder
   that does not exist is missing. A refused load fails the start, keeps the
   stored id and opens no new session in its place; Restart harness probes
   again.
3. Build the environment: what a PTY Claude harness gets (PATH merge, the
   user's extra env, the room identity variables), minus the terminal-only
   variables and the inherited `CLAUDE_CODE_CHILD_SESSION`.
4. Refuse the start unless Claude Code's record or Skein's own says the
   folder is trusted (see "Folder trust"). Nothing of the adapter has run
   yet.
5. Find the adapter, check its version, find `claude`, spawn the adapter.
   At the spawn its environment also gets `CLAUDE_CODE_EXECUTABLE` (the
   `claude` found, or on Windows the `claude.exe` behind an npm `.cmd`
   shim, #959) and `CLAUDE_AGENT_ACP_PROTOCOL=v1`, and has the `GIT_*`
   variables removed. "claude was not found" is a start failure like a
   missing adapter.
6. ACP handshake, then `session/new` or `session/load`. The handshake
   declares one client capability, `elicitation.form` (see "Questions"). Skein's plugin
   folder goes in `_meta.claudeCode.options.plugins` and `mcpServers` is
   empty, so the review and mail tools reach the session through the
   plugin's own `.mcp.json`, as in PTY mode. The record's agent goes in
   `_meta.claudeCode.options.agent` on the same call, and skeind then
   checks the reply (see "Agent selection"). A resume is `session/load`,
   not `session/resume`: the adapter replays the stored conversation as
   session updates before it answers (`user_message_chunk`, each with a
   `messageId`; `tool_call`; `tool_call_update`; `agent_message_chunk`, one
   whole chunk per message). It does not replay usage, the session title,
   option updates, permission requests or questions, and replayed items carry no
   timestamps. The reply has the same fields as a resume reply. The call has
   a limit of 180 s.
7. Set the permission mode `default` explicitly (`PERMISSION_MODE`). Left
   alone, a new session would default to a mode that asks nothing and a
   resumed one would keep whatever mode its transcript last had.
8. Write the session id back. The adapter chooses the id of a new session;
   skeind records it on the harness the way a PTY spawn does, as a
   field-level edit, only over the value this start read.
9. Set the harness's saved options on the session, the model first and then
   the effort, and only then log the first option snapshot. The record is read
   just before this, so a pick saved while the adapter was starting is the one
   set. The first set request with no answer ends this step (see "Saved
   options").
10. Attach the Claude transcript tail on that session id and send the launch
    signal.

A start that fails (adapter missing, wrong version, handshake refused) is
logged once (`structured: the session did not start`) and the phase reads
exited. The same message goes on the harness's update stream as a
`skein_start_failed` item, so the view shows it (see "Session updates
stream"). The reconcile does not retry it. A change to the record, Restart
harness, or a view asking for the harness starts a new attempt, and each
failure logs once. A message about a missing or wrong adapter names the
pinned version and the install command, never a local path. A folder trust
refusal is logged as `structured: start refused, folder trust` instead. Its
`skein_start_failed` item also carries a `code`, `folder_untrusted` or
`folder_trust_unreadable`, and other failures carry none. It is otherwise a
failed start like any other. A saved option never fails the start (see
"Saved options").

### The harness-started event

A successful structured start emits one `skein://harness-started`, through the
same code as a PTY start (`harness_runner/started.rs`,
`structured_start_kind`).

- `start` is `resumed` when skeind asked the adapter to load the stored
  session id (the probe answered exists or unknown) and the load succeeded;
  a failed load fails the whole start.
  Otherwise it is `fresh`. `shell` never applies. The code also compares the
  ids, a defensive guard that cannot differ today: the adapter's reply carries
  none.
- `sessionDropped` is true only when a stored id existed and the probe of the
  session store answered missing.
- `initiator` is the one of the request.
- A refused or failed start emits nothing, and so does an ensure that finds
  the session running.

### Folder trust

A session started through the adapter never shows Claude Code's "trust this
folder?" question. It treats the folder as trusted. So the folder's hooks,
`env` settings and `.mcp.json` servers ran unasked. Hooks and MCP servers ran
when the session opened, before any prompt. Claude Code documents this for
all `-p` and SDK sessions. Only the folder's permission allow rules are held
back.

Skein now checks first (#1094). Before every structured start, new or
resumed, skeind asks two records (`harness_runner/structured.rs`). Either one
is enough:

- Claude Code's own trust record:
  `projects[<folder>].hasTrustDialogAccepted` in `.claude.json`
  (`structured/trust.rs`). The file is in the home directory, or under
  `CLAUDE_CONFIG_DIR` when the session's environment sets it. The home
  directory is the one the session's environment names. A `.config.json` in
  `.claude` (or in `CLAUDE_CONFIG_DIR`) counts too. Skein only reads it.
- Skein's own record (#1120): the `folder_trust` table in skeind's sqlite
  database (`db/folder_trust.rs`), one per host. If it cannot be read at a
  start, it does not count.

Unless one of them covers the folder, the start is refused and the pane asks.

There are two ways to trust a folder:

- Answer the trust card in the structured view. The yes goes into Skein's
  record, and the harness starts.
- Switch the harness to the terminal view, start it there once, accept
  Claude's question, then switch back. The yes goes into Claude's record.

Skein does not write Claude's record. Claude Code's lock on its config file is
not reliable for another program, there are open upstream reports of lost
writes and resets, and the file holds the user's secrets and settings. So
after a yes on the card, the terminal view still asks Claude's own question
once. Until Claude itself trusts the folder, Claude Code also keeps ignoring
the folder's pre-approved tool rules (`permissions.allow`) in structured mode.

A yes on the card is stored for one folder: the repository root, the main
checkout for a linked worktree that passes the check below (for a bare
repository, the bare directory), or the folder itself outside a repository.
It covers the folders the rule below lets a Claude record cover. It holds until
it is removed in Settings, and the first answer wins. The row records whether a local or a remote
client answered. The table is left out of the database's `.bak` snapshots, so
a restored snapshot asks again. Skein refuses to store a yes that would cover
too much (`not_storable`): the session's home directory, a folder above it, or
a filesystem root. The daemon user's own home directory and the folders above
it are refused too, which matters when an environment profile points the
session's home elsewhere.

The rule, for both records:

- A repository is judged by its root: trusting it covers the folders inside.
  A record for a folder between the root and the room's folder counts too. A
  linked worktree is also covered by its main checkout, but only when the main
  checkout's own git directory lists that worktree. The entry that vouches for
  it must be in that git directory, outside the folder being checked. For a
  bare repository the record of the bare directory covers its listed
  worktrees.
- A trusted parent folder never covers a repository inside it.
- Outside a repository, a trusted ancestor covers the folder. When the
  folder is reached through a link, the link's parents do not count.
- How a folder is spelled in the record does not matter: slash direction,
  and letter case on Windows.
- If Claude's record cannot be read and neither record says trusted, the start
  is refused with a different message. It names the file, never its content.
  The daemon log does not name it.

#### What the card shows

The card lists what the folder would bring. The daemon reads the folder's own
files for it (`structured/brings/`) and runs nothing:

- `.claude/settings.json` and `.claude/settings.local.json` in the folder, and
  `settings.local.json` at the repository root and the main checkout.
- `.mcp.json` in the folder and in every parent.
- The frontmatter of skills, commands and agents under `.claude/`, from the
  folder up to the repository root (only the folder itself outside a
  repository).
- Plugins inside skills (`.claude-plugin/plugin.json`).
- Workflow scripts in `.claude/workflows/`, `.claude/scheduled_tasks.json` and
  `.claude/loop.md` in the folder.

The items are in seven groups: hooks, MCP servers, helper commands,
environment variable names, pre-approved tools and folders, plugins and other
settings.

- Helper commands include the settings keys `subagentStatusLine` and
  `proxyAuthHelper`.
- A top-level settings key that Skein has no rule for is listed by name under
  "Other settings", after the known items, unless its value is null. Past the
  group's 40 shown items it is only counted. `$schema` is ignored.

- Environment values, and the `env` and `headers` values of MCP servers, are
  never shown. Command text, arguments and URLs are shown as written, so a
  secret written into one of those is visible on the card.
- Control characters become spaces, and characters that reorder or hide text
  are removed. The folder path on the card is cleaned of both too, like every
  other text from the folder. The stored record keeps the real path.
- A text is cut at 300 characters. A group lists 40 items and shows its real
  total.
- At most 1 MiB of a JSON file and 64 KiB of a markdown file are read. A
  larger JSON file is listed as not inspected. A directory listing stops at
  500 entries, one inspection at 5000, and `commands/` and `agents/` are
  walked three levels deep.
- Links are not followed, and only regular files are opened. A linked file or
  folder, or anything else that is not a regular file, is listed as not
  inspected. So is a network or device path on Windows.

The card does not inspect instruction files (`CLAUDE.md` and the like), what a
listed command or an installed plugin does when it runs, or git's own
configuration.

#### The answer

The report carries a token: a hash of the bytes read from every inspected
file, of the not-inspected lines with each such file's size and modified time,
and of the folder a yes would trust. An accept whose token no longer matches is
refused `changed`, and the card reads the list again. The token has limits:

- For a link it covers the link itself, not what the link points at.
- Files past the entry limits are not covered. For a markdown file over
  64 KiB it covers the first 64 KiB and the length.
- There is a short window between the accept's check and the adapter reading
  the files.
- After a yes, later changes do not ask again, as in Claude Code.

After an accept, skeind starts that harness. The yes is stored before the
start, so a start that fails for another reason returns `start_failed` and the
trust stays. Other refused harnesses in the same folder stay refused until
they are restarted or their own card is answered.

A paired desktop client may read and answer the question for a remote host's
rooms. For a remote origin the harness's start folder, and the folder a yes
would trust, must both be inside the remote scope
(`dispatch/remote_scope/gate.rs`). If the second one is not, both requests are
refused `trust_out_of_scope`. This is deliberate: that question must be
answered on the host itself.

The report has one exception to the scope. It lists the MCP servers of the
`.mcp.json` files in every parent folder of the room, also parents outside the
scope, with their names and commands. They run after a yes, so the answer must
be informed.

No agent can answer: the agent API has no route for it, and names such as
`trust_folder` are refused by name (`agent_api/mcp.rs`). This has a limit. An
agent that runs as the same user can still edit files on disk, including
Claude Code's own record. It could also connect to skeind's owner-only local
socket and send the accept request as a local client. The card protects the
user's decision inside Skein's own interfaces. It is not a boundary against a
process that runs as the same user.

```mermaid
sequenceDiagram
    participant V as View
    participant F as App forwarder
    participant D as skeind
    participant C as Claude record, read only
    participant S as Skein record
    participant P as Folder files
    participant A as claude-agent-acp
    D->>C: is the folder trusted
    D->>S: is the folder trusted
    D-->>V: start failed marker with a code, on the stream
    V->>F: read the trust report
    F->>D: structured folderTrust
    D->>C: is the folder trusted
    D->>S: is the folder trusted
    D->>P: inspect the files
    D-->>F: report with a token
    F-->>V: report shown on the card
    V->>F: the user says yes
    F->>D: structured folderTrustAccept with the token
    D->>P: inspect the files again
    alt the token matches
        D->>S: store the trusted folder
        D->>A: start the session
        D-->>V: started, on the stream
        D-->>F: reply null
    else changed
        D-->>F: error changed
        F-->>V: error changed
        V->>F: read the trust report again
    end
```

Caption: how a refused start is answered from the card. Renders "Folder trust"
and "The `structured` requests"; non-normative, the text is authoritative. The
first three arrows are the refused start. The diagram shows only the accepted
and the `changed` outcomes of an answer.

#### Seeing and removing trusted folders

Settings > Trusted folders, in the Daemon group, lists Skein's own record
(#1134). Each host has its own record, and the page follows the host selector.
A host that is offline or runs another protocol version cannot be selected;
the page names it. A connected skeind that does not know the requests is told
to update.

Removing a folder removes only Skein's row. A folder that Claude Code trusts
stays trusted. The next structured start asks again, unless another row or
Claude's record still covers the folder. A running session is not stopped.

A paired desktop client sees and removes only the entries whose stored folder
is in the remote scope, because that is all it may reach on the host. The
others are only counted, never named. Removing one of them answers
`unknown_folder`, exactly as for an entry that does not exist, so the client
cannot probe for them. A peer daemon and the agent API get neither request.

### Agent selection

A PTY Claude harness is started with `--agent`. A structured one has no
argv, so the runner passes `Harness.agent` (blank = none) to the session
(`structured/session.rs`):

- The agent is sent as `_meta.claudeCode.options.agent`, on both
  `session/new` and `session/load`, beside the plugin option.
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

ACP carries prompts, permission requests, questions and cancel. It does not replace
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
first, and releases it when the last one is answered and no question is open
(see "Questions"): to `running`, with no notification, or through `running` to
`waiting`, with the usual end-of-turn notification, if the turn had already
ended and no delegated work is still running. A subagent's dialog is tied to the subagent through the
sidecar `toolUseId`.

A permission request that arrives while a session is still starting, or that
no live session can take, is answered `cancelled` at once and shows no dialog.
A failed start leaves no pending request.

### Questions

Claude asks the user with its `AskUserQuestion` tool. The adapter offers that
tool only to a client that declares `clientCapabilities.elicitation.form`;
without it the tool is disabled for the session. Skein declares exactly that,
`form` and not `url` (#1169).

A question arrives as the agent request `elicitation/create`, with `mode`
(`form`), `sessionId`, `toolCallId`, `message` and `requestedSchema`. There is
no `session/request_permission` for it. The schema has these properties, with
N counting from 0:

- `question_N`: one question. A single choice is `type: string` with `oneOf`,
  a multi-select `type: array` with `items.anyOf`. Each choice's `const` is its
  label.
- `question_N_custom`: the typed answer to it.

With one question its text is in `message`. With several, each `question_N`
carries its own in `description`. Skein replies `accept` with the content,
`decline` or `cancel`.

```mermaid
sequenceDiagram
    participant C as Claude
    participant A as claude-agent-acp
    participant K as skeind ACP client
    participant Q as Question store
    participant V as Client
    C->>A: AskUserQuestion
    A->>K: elicitation/create
    alt not a question form
        K->>Q: offer the form
        Q-->>V: form_declined on the stream
        K-->>A: cancel, at once
    else a question
        K->>Q: offer the form
        Q-->>V: question_request on the stream
        Q-->>V: count event skein://structured-questions
        V->>Q: structured.questions
        Q-->>V: the open questions
        alt the user answers or declines
            V->>Q: structured.questionAnswer (questionId)
            Q->>A: accept or decline
            A->>C: the user's answer
            Q-->>V: question_resolved (answered or declined)
        else the turn is cancelled
            V->>K: structured.cancelTurn
            K->>A: session/cancel
            Q-->>V: question_resolved (withdrawn)
            Q->>A: cancel
            A->>K: $/cancel_request
        end
    end
```

Caption: a form that is not a question, and a question that is answered,
declined or closed by a turn cancel. The adapter withdrawing a question and the
session ending are not drawn; the list under "The store" has every way a
question closes. Renders this section, `acp/connection.rs` and
`structured/questions.rs`; non-normative, the text is authoritative.

**What counts as a question:** a `form` request with a `toolCallId` whose
schema parses, with at most 16 questions, 32 options each and labels of at most
512 bytes. A label is never cut, because the answer must equal it. A longer
header is cut at 256 bytes, and a longer question text, option description or
preview at 4096 bytes. Everything else is not a question: an MCP server's form,
the adapter's refusal-fallback form, a question over those limits, `url` mode.
Skein answers it `cancel` at once and publishes a `form_declined` item with the
request's `message` (cut at 512 bytes). The transcript shows "Skein declined a
form request it cannot show." with the message on one line, cut at 200
characters. A form that no live session can take is answered `cancel` with no
item, and parameters that do not parse get the JSON-RPC error -32602. Skein
never leaves a form request unanswered.

**The store** (`structured/questions.rs`) is in memory only, per harness,
oldest first, and separate from the permission dialogs' store. Each question
gets an id of the daemon's own (`q_` and 32 hex characters), and a client
answers by it. The adapter's request id restarts at 0 in every adapter
session, so it stays inside the store, to reply to the adapter and to match
`$/cancel_request`. A question leaves the store in one of these ways:

- A client answers or declines it.
- The adapter withdraws it (`$/cancel_request`).
- The turn is cancelled: after sending `session/cancel`, Skein closes the open
  questions and replies `cancel` to each itself. The adapter also withdraws
  them.
- The session ends or is stopped: they are dropped, with no reply.

Each way publishes `question_resolved` and the count event. Its `outcome` is
`answered` or `declined` for the first way and `withdrawn` for the others, and
it never carries the answer. The first answer wins, and only one reply per
question reaches the adapter.

**Phase, notification and send gate.** While a permission dialog or a question
is open the harness is in the `permission` phase, and it is released only when
both stores are empty. Both stores move the phase through one place
(`structured/dialog_phase.rs`). A `permission` phase that the adapter opened
is left only when the adapter side resolves it or the process exits, and a
fresh spawn replaces the record (`harness_phase/machine.rs`). Transcript rows
(a tool result of any agent, a user prompt, an awaiting-prompt signal, a
vanished transcript) and keystrokes do not clear it. Terminal-mode permissions
are cleared by those as before. When a dialog is released and the turn had
already ended while it was open, the harness goes to `waiting` at once, unless
delegated work is still running; it then stays `running` until that settles. A turn
cancel closes the open questions itself, but not a permission dialog: until the
adapter withdraws it or the user answers it, the harness stays in `permission`
with the dialog listed in the dock (the session ending or the harness being
stopped closes it too). A question shows with the `question` marking, so the
notification says "has a question", as in terminal mode. When both are open the
phase shows the permission dialog's tool, when the request named one. While the
phase is `permission` the send gate refuses typed, queued
and mailed prompts with the code `permission`; the reason text is "the harness
is waiting on a question" when the phase shows a question, and "the harness is
waiting on a permission dialog" otherwise. Held mail goes out after the answer
and the end of the turn.

**Who may answer.** The local app and a paired remote device. Like the
permission pair, `questionAnswer` and `questions` for one harness claim no
folder at the remote gate; the host-wide `questions` list is filtered to the
device's scope (see "The `structured` requests"). The agent API, the hooks and
a linked (peer) daemon have no way to. A question sends no push notification and writes no audit row: those belong to the approvals design
([skeind-p4-design.md](skeind-p4-design.md), #587), which does not cover
questions yet.

### Prompts

Mail, nudges and prompt-library items go through the same one deliverer as
for a PTY. A prompt is still refused while a permission dialog or a question
is open (see "Questions", which also gives the reason text), or the harness is not at a safe stopping point. Only the
terminal-settle and paste-mode rules are skipped for a structured harness
(there is no PTY output); the prompt goes out as one
`session/prompt` (`prompt_delivery/structured_port.rs`). A file drop is
refused: there is no terminal to insert into.

An accepted send means that the prompt is queued, in order, for the adapter,
not that the adapter has read it. The prompt box empties then. If the adapter
dies at that moment, the turn ends with an error and the message is not given
back. Waiting for the write instead would let one stuck adapter hold up
delivery to every harness.

### Pasting an image

An image pasted into the structured view's prompt box goes with the message
(#1170). Pasting is the only way in: dropping an image file is not supported,
and mail, nudges and prompt-library items carry text only.

- **Formats:** PNG, JPEG, GIF and WebP, the ones Claude and the adapter take.
  A screenshot is normally PNG.
- **At most 5 per message.**
- **5 MB of base64 each** (5,000,000 characters). That is the limit of Amazon
  Bedrock, the lowest of the hosts Claude runs on.
- **Scaled to 2576 px on the long side.** No model uses more, and past 20
  images in one API request each must be under 3000 px. An image within both
  limits is sent with its bytes unchanged.
- **Re-encoding.** An image over either limit is drawn again in its own format,
  and as JPEG (on white, since JPEG has no transparency) if that is still over
  5 MB. A GIF drawn again becomes a PNG of its first frame, so it loses its
  animation. Where the webview cannot write the format, the image takes the
  type of what was written.
- **Text wins.** A clipboard with both text and an image pastes the text only:
  Word and Excel add a picture of what was copied.
- **An image alone is a message.** No text is needed.
- **Submit waits.** While a pasted image is being prepared the message cannot
  be sent or queued, so it never leaves without it.
- **A refusal is a notice and leaves the text alone:** another format, a sixth
  image, over 5 MB after scaling, an unreadable image, or a paste while a
  message is waiting to send.

The box shows a thumbnail of each image, with a button to remove it while the
message is a draft. A held message that returns to the draft returns with its
images. They are in the view's memory only.

```mermaid
sequenceDiagram
    participant V as Prompt box
    participant D as skeind deliverer
    participant S as Update stream
    participant A as claude-agent-acp
    participant C as Claude
    V->>V: 1 paste, check and scale
    V->>D: 2 sendPrompt (body, images)
    D->>D: 3 check the images, then the send gate
    D->>S: 4 echo: text, then images without data
    S-->>V: user_message_chunk, shown as text and labels
    D->>A: 5 session/prompt: text block, then image blocks
    A->>C: 6 the prompt
```

Caption: a prompt with an image, from the paste to Claude. Renders this
section, `app/src/structured/useImagePaste.ts`,
`prompt_delivery/send.rs` and `harness_runner/structured.rs`; non-normative,
the text is authoritative.

1. The view takes the pasted files, checks type and count, and scales or
   re-encodes what is over a limit (`promptImages.ts`, `prepareImage.ts`).
2. `sendPrompt`, in the `delivery` group, carries `images` beside `body`, each
   a `mimeType` and base64 `data`. Protocol 18 has it, without a bump of its
   own, because no release had carried 18. A remote room takes the same path.
3. skeind checks count, type, size and base64 again
   (`prompt_delivery/images.rs`): it is the authority, not the view. It then
   applies the send gate. A harness that is not structured is refused images.
4. The adapter does not echo a live prompt, so skeind publishes it, before
   sending. An image in it has `data` empty and `size` set to its byte count:
   the update log is 4 MiB, and a few full images would push older messages
   out. The view shows a label, such as "Image · PNG · 420 KB", never the
   picture.
5. One `session/prompt`: a text block, then the image blocks. With images and
   blank text there is no text block.
6. The adapter hands the prompt to Claude Code.

A resumed session replays the user's messages with the images in full.
`structured/translate.rs` empties `data` and sets `size` before they reach the
log, so history shows the same labels.

### Stop, restart, switch

- Stopping a harness closes the adapter's stdin, waits 2 s and then ends
  the process tree.
- When the adapter exits by itself, the waiter reaps it and on macOS and
  Linux asks whether its process group still has members. If so, the group
  is signalled (SIGHUP, then SIGKILL after the grace period), so a Claude
  Code child does not outlive its adapter (#959). This is the only moment
  that is safe: a later stop starts no new signal to a reaped leader's
  group, since its id may have been reused.
- Restart harness starts a new session that resumes the same Claude
  session. The adapter ending by itself reads as an exit, like a PTY that
  exited. So does Claude Code dying under a live adapter (see "When the agent
  is gone").
- A view that asks for a terminal on a structured harness is refused with
  the code `structured` ("this harness runs in structured mode
  (experimental); it has no terminal"); a client shows that sentence in the
  pane.
- Switching back to `pty` stops the adapter and starts the PTY, which
  resumes the same session.

### When the agent is gone

The adapter is its own process and runs Claude Code as its child. It stays
alive when Claude Code dies, and it never starts Claude Code again by itself.
So the end of the adapter is not the only end skeind has to see.

```mermaid
flowchart LR
    subgraph AD["adapter process: claude-agent-acp"]
        CC["child process: Claude Code"]
    end
    AD -->|"1 process exits"| END["Core::end"]
    AD -->|"2 stdout closes"| END
    AD -->|"3 agent-gone error to a prompt or set option"| END
    AD -->|"4 session/status probe, every 10 s"| END
    AD -->|"5 probe cannot be written"| END
    END --> HK["Hooks::ended"]
    HK --> UI["phase exited, ended on the stream, adapter reaped"]
```

Caption: the five ways a session ends without being stopped, and the one path
they share. Renders this section, `structured/events.rs`,
`structured/probe.rs` and `harness_runner/structured_hooks.rs`;
non-normative, the text is authoritative.

1. The adapter process exits. The reason is `exited`.
2. The adapter's stdout closes. The reason is `disconnected`.
3. A prompt or a set-option request fails with an agent-gone error
   (`structured/agent_gone.rs`): `-32002`, or `-32603` with the adapter's
   "process exited unexpectedly" or "session has ended" wording. The reason is
   `exited`.
4. The liveness probe (`structured/probe.rs`) sends `session/status` every
   10 s for the life of the session. Only `open` is healthy. Any other status,
   or an agent-gone error, ends the session with reason `exited`.
5. The probe cannot be written, because the adapter's stdin is closed or
   broken while the process lives. The reason is `disconnected`. The probe
   first waits a moment, so that an adapter that is exiting ends as 1, with its
   exit code.

**The rule for a client:** every end that is not a stop is preceded by exactly
one `turn_ended` for each open turn: `error` when skeind closes it, or the
prompt's own result if that came first. A `stopped` end closes the open turns
by itself, with no `turn_ended`. A turn gets at most one `turn_ended`, and none
after `ended`, so a client must still treat `ended` as closing the turn. The
structured view does (`app/src/structured/transcript.ts`, `SESSION_ENDED`).

What the user sees for 3 and 4: phase `exited` and one `ended` on the stream
with reason `exited`. A request to set an option that
finds Claude Code gone answers `not_running`, not `rejected` with the adapter's
message. The adapter is reaped in the background. The session is
not started again. Restart harness resumes the same conversation. Stop and
restart are unchanged: they close the hooks first, and the stream says
`stopped`.

- A prompt error that is not agent-gone leaves the session alive. Every failed
  prompt, one whose send fails at once included, logs a warning with the error
  kind and code, never the adapter's message text, which is outside text.
- A probe whose write fails ends the session (5 above). A probe that times out
  or fails another way does not. An adapter without `session/status` logs one
  warning and is not probed.

Measured on Linux with adapter 0.117.0 and Claude Code 2.1.358, with SIGKILL
on the Claude Code child only: mid-turn the prompt failed with `-32603` within
about 10 to 30 ms. Idle, the adapter said nothing, and `session/status` then
answered `saved`, or `-32002` for a session that never had a prompt. Not tried
on Windows or macOS.

**Decision: skeind does not advertise the adapter's "session failure"
capability** (`clientCapabilities._meta.jetbrains.air`). Advertising it
switches the adapter into JetBrains AIR mode. Measured: a killed turn then
comes back as a successful `end_turn` with the failure only in `_meta`, and
tool updates lose `_meta.claudeCode.toolName` and the first tool call its raw
input. skeind and the structured view read both.

## Session updates stream

A structured harness has no terminal, so what the session does reaches a
client as a stream of `HarnessUpdate`s (`skein-proto` `harness_update/`,
#939), wrapped in `StructuredStreamItem`s. The update type is named after
ACP's `session/update` variants and is kind-neutral: what
`_meta.claudeCode` means is known only to the translator
(`structured/translate.rs`). Phase is not part of it; the phase machine
stays the one authority.

```mermaid
flowchart LR
    AD["claude-agent-acp, stdio"] -->|"session/update, load replay included"| RL["ACP read loop"]
    RL --> TR["translate"]
    RL -->|"session/load reply: end of history"| SS
    TR -->|"update"| OV["overlay confirmed values"]
    OV -->|"update"| SS["StructuredStream: log and seq"]
    ST["session start reply"] -->|"option list"| RA["set saved options again"]
    SV["harness record: sessionOptions"] -.->|"model, effort"| RA
    RA -.->|"session/set_config_option"| AD
    RA -->|"config_option_update snapshot"| SS
    RA -->|"skein_option_dropped"| SS
    SF["failed start"] -->|"skein_start_failed"| SS
    SC["setConfigOption reply"] -->|"config_option_update"| SS
    SC -.->|"save model or effort pick"| SV
    RA -.->|"confirmed model, effort"| OV
    SC -.->|"confirmed model, effort"| OV
    PD["prompt delivery"] -->|"user_message_chunk"| SS
    PR["session/prompt response"] -->|"turn_ended"| SS
    PM["permissions store"] -->|"permission_request, permission_resolved"| SS
    QS["question store"] -->|"question_request, question_resolved, form_declined"| SS
    SS -->|"StreamKind Structured"| FW["app forwarder: structured_attach"]
    FW -->|"Tauri Channel"| API["structured/api.ts subscribeStructured"]
    API --> VW["structured view, #938"]
    PM -.->|"event skein://structured-permissions"| API
    API -.->|"pull: permissions, permissionAnswer, cancelTurn"| PM
    QS -.->|"event skein://structured-questions"| API
    API -.->|"pull: questions, questionAnswer"| QS
```

Caption: how one session update reaches a client. Renders this section and
the files in "Where the code is"; non-normative, the text is authoritative.
Dotted edges are the side paths beside the stream (the count events, the
pull requests, the reads and writes of the saved options, and the confirmed
values the overlay uses); the view is described in "The structured view".

1. The adapter sends `session/update`; the ACP read loop hands each to the
   translator. A tag it does not model becomes `unknown` with the raw JSON.
   On a resume, the updates the read loop routes before the `session/load`
   reply are the replayed history and the ones after it are live. The
   boundary is marked on the read thread, when it routes the reply. In an
   adapter's `config_option_update`, a model or effort value the adapter has
   confirmed in this session replaces the one it sent, before the update is
   logged or sent on. This covers the updates held during the start too (see
   "Saved options").
2. `StructuredStream` gives each item a `seq` and appends it to the
   harness's log, then sends it to every attached subscriber, under one lock.
3. Seven producers write beside the adapter: prompt delivery (the user's
   own prompt, see below), the `session/prompt` response (`turn_ended`), the
   permission store (`permission_request`, `permission_resolved`), the question
   store (`question_request`, `question_resolved`, `form_declined`), the session
   start (one `config_option_update` snapshot right after `started`, the two
   history markers of a resume, and one `skein_option_dropped` per saved
   option it dropped), the reply to `setConfigOption` (the new
   `config_option_update`) and a failed start (`skein_start_failed`).
4. The app's `structured_attach` opens a socket stream (`StreamKind::
   Structured`) and forwards each item over a Tauri `Channel`;
   `subscribeStructured` in `app/src/structured/api.ts` is the TS side.

### What a client sees

`attach` replies `{"attachId":n}`. The stream then delivers, in order:

1. `attached`: always first. Carries `sessionId` (null before any session
   started in this skeind), `running`, and `truncated` (the replay lost its
   oldest items to the log cap).
2. The daemon's log of the current session, in `seq` order: `started`, then
   `update` and `ended` items. For a resumed session with at least one
   replayed item the order is: `started`; the `config_option_update`
   snapshot; `unknown` with tag `skein_history_begin`; the replayed items;
   `unknown` with tag `skein_history_end`; then live items. A new session or
   an empty history has no markers. The markers use the existing `unknown`
   shape, so no wire type changed and `PROTO_VERSION` did not move. The view
   depends on them to tell history from live items (see "The structured
   view"): without them a replayed prompt would read as a turn that never
   ends. A start that dropped a saved option then logs one `unknown` with tag
   `skein_option_dropped` for each. These come after the snapshot, after the
   history markers when there are any, and after the updates held during the
   start.
3. `live`: the replay is finished, what follows is live.
4. Every later item, live.

Late attach is therefore the normal case, and a consumer needs one rule: it
resets its state on `attached` and on `started` (a new session began and the
log was cleared), then applies items in order. Items carry `seq`, per
harness, strictly increasing from 1 for the daemon's lifetime and never
reset, not even by a restart of the harness. An attach replays and registers
under the same lock, so it misses and repeats nothing.

- `started` (`seq`, `sessionId`): a session started; the log was cleared.
  Updates that arrived while the session was still starting, the replayed
  history among them, are held and come after it and after the snapshot.
- `update` (`seq`, `update`): one `HarnessUpdate`.
- `ended` (`seq`, `reason`): the session ended. It closes every turn still
  open, and no `turn_ended` follows it; unless the reason is `stopped`, each
  open turn gets its `turn_ended` just before it (see "When the agent is
  gone"). The reason is `exited` (the adapter process ended by
  itself, or skeind found Claude Code gone), `disconnected` (its connection
  dropped) or `stopped` (the daemon stopped it). Of `exited` and
  `disconnected`, a running session reports the one noticed first, so an adapter
  that was killed can read `disconnected`. The stream stays open and the log stays,
  so a view can still show a finished session; the next successful start
  clears it. A start that fails emits neither `started` nor `ended`. It keeps
  the previous session's log and appends one `unknown` update with tag
  `skein_start_failed` and `raw` `{"message": "<why it failed>"}`. The
  next successful start clears it with the rest of the log.
- The stream stays open across restarts of the harness. It ends on a
  detach, a page reload, a lost connection, or when the harness is removed,
  its room archived or the harness switched back to PTY (its log is then
  forgotten).
- The log is bounded to `LOG_CAP_BYTES` (4 MiB of serialized items); the
  oldest go first and `attached.truncated` says so on the next attach. The
  newest item stays however large. An attach replays the whole log in one
  burst, so up to 4 MiB of items are queued on the connection at once; the
  per-connection outgoing backlog limit is `MAX_STREAM_BACKLOG` (64 MiB,
  `transport/outgoing.rs`), past which the connection is closed.
- A conversation larger than the cap is cut, oldest first, while the start
  holds it, and `raw.truncated` on `skein_history_begin` says so. The head of
  the session's log (`started`, the snapshot and the begin marker) is never
  evicted. Later eviction removes the oldest items after that head, and
  `attached.truncated` reports it. When the
  end marker is evicted the begin marker is removed with it, so a later attach
  sees no history bracket and `attached.truncated` is true. A history within
  the per-item envelope overhead of the cap can lose some items with
  `raw.truncated` false, since the held size counts the bare updates and the
  log adds an envelope to each.

What the log holds from before this start: the history `session/load`
replays, between the two markers (user prompts, tool calls and their updates,
agent replies). It does not hold earlier usage, option changes, the session
title, permission dialogs or questions. The two kinds of user prompt come from different
places: a LIVE prompt is not echoed by the adapter, so the daemon synthesises
it as a `user_message_chunk`, published before the prompt is sent; a HISTORY
prompt comes from the adapter.

### The updates

| `sessionUpdate` | Source | Meaning |
| :-- | :-- | :-- |
| `user_message_chunk` | ACP type; live: Skein, history: the adapter | the user's prompt; a live one is synthesised by the daemon, a replayed one comes from `session/load`. An image in either has its type and `size` and empty `data` (see "Pasting an image") |
| `agent_message_chunk` | ACP | a chunk of the agent's reply |
| `agent_thought_chunk` | ACP | a chunk of its reasoning |
| `tool_call` | ACP | a tool call as first announced (`parentToolCallId` ties it to a subagent's `Agent` call) |
| `tool_call_update` | ACP | a change to a tool call; an absent field is unchanged |
| `plan` | ACP | the plan's entries |
| `available_commands_update` | ACP | the slash commands now available |
| `current_mode_update` | ACP | the permission mode changed |
| `config_option_update` | ACP, and Skein at each session start | the session's options, always the full list: select options as `{id, name, description?, category?, currentValue, options: [{value, name, description?}]}`; `agent` is dropped, the record owns it (#947) |
| `usage_update` | ACP | context used and size, with cost when reported |
| `turn_ended` | Skein | the turn ended; `stopReason` from the `session/prompt` response, or `error` when it failed. A turn still open at a `stopped` end gets none |
| `permission_request` | Skein | a permission dialog opened (a `PendingDialog`) |
| `permission_resolved` | Skein | the dialog with that `requestId` is gone |
| `question_request` | Skein | the agent asked one or more questions (a `PendingQuestion`, in `question`) |
| `question_resolved` | Skein | the question with that `id` is gone; `outcome` is `answered`, `declined` or `withdrawn`, never the answer |
| `form_declined` | Skein | Skein cancelled a form request that is not a question; `message` is the request's own text |
| `unknown` | either | `{tag, raw}`: an update not modelled, kept raw so nothing is dropped |

Tags passed through raw as `unknown` today: `plan_update`, `plan_removed`,
`session_info_update`, `notice`,
`compaction_update`, `compaction_summary_chunk`, `subagent_update`,
`session_message`, `session_message_chunk`, and every other tag. A modelled
tag whose body does not parse also becomes `unknown`.

Skein makes four `unknown` updates of its own. They are not adapter tags
passed through:

| `tag` | `raw` | Meaning |
| :-- | :-- | :-- |
| `skein_history_begin` | `{"truncated": bool}` | what follows is replayed history; `truncated`: the oldest of it was dropped to the cap |
| `skein_history_end` | `{}` | the history ends; what follows is live |
| `skein_start_failed` | `{"message": "..."}` | a session start failed, with the sentence saying why |
| `skein_option_dropped` | `{"configId": "...", "value": "...", "current": "..."}` | a saved option was dropped at this start (#963); `current` is the value the session is on, absent when it does not have the option |

## The structured view (#938)

A harness whose record says `frontEnd: structured` shows
`app/src/structured/StructuredView.tsx` instead of a terminal;
`HarnessPaneBody.tsx` mounts it. The pane has five parts:

- **Header** (`StructuredHeader.tsx`): the mode and model pickers (#947, see
  "Mode and model pickers"), a context meter from the latest `usage_update`,
  and "Open in terminal". Pressed mid-turn, the button first shows a warning
  strip, because the switch restarts the harness and ends the turn. The bar
  stays on one line: as the pane narrows (640px by default, 320px at least) it
  drops, in this order, the session id, the "experimental" tag, the meter's
  bar, the "structured" tag, the token counts (the percentage stays, and a
  click shows them) and the terminal button's text. After that, long picker
  labels shorten. In a pane of 970px or less a failed pick's message takes a
  line of its own under the bar. The widths are in `headerNarrow.css` (#1121).
- **Transcript** (`StructuredTranscript.tsx`): the conversation. Agent
  replies render as Markdown (`ProseView.tsx`, through the Files preview's
  sanitised `paintMarkdown`); tool calls reuse the Live Context tool rows
  (`ToolCallView.tsx`, `ToolBody.tsx`, `toolPayload.ts`), with diffs from
  `diffText.ts`. A call the user cancelled reads "cancelled" and one whose dialog
  they answered No reads "refused", not "failed", and the text the model got
  instead of a result is not shown as output. A cancel is known live from the
  adapter's `_meta.claudeCode.nonExecutionKind`; replayed calls lack it, so
  there, and for a refusal, the text itself tells (`claudeRows.ts`). A subagent's calls nest under its `Agent` call by
  `parentToolCallId`; turns are separated; a permission request leaves a
  marker where it was asked. A saved option the start dropped is a notice row:
  "Saved <option> <value> is no longer available. Using <current>." ("Using
  the default." when there is no current value). The replayed history of a resumed session
  (between the two markers) is shown as history: it never starts or ends a
  turn, has no time, and never merges with live messages. Each earlier user
  message starts a new turn line, and a divider "earlier conversation" closes
  the history ("earlier conversation · older messages are not shown" when the
  daemon cut it). Claude Code's own rows in that history are not shown as
  messages: its `[Request interrupted by user]` marker (both forms) draws the
  same "cancelled" line a live cancel does, and the "No response requested." it
  fills in for a turn without a reply is left out (`claudeRows.ts`). Neither
  rule touches live messages. After a restart seen live, a divider above the new log reads
  "harness restarted · conversation resumed" when history follows it and
  "harness restarted · new session" when none does. A late attach to a session
  that was not resumed closes what it replayed with "replayed from session · N
  earlier turns". A late attach to a resumed one shows only the "earlier
  conversation" divider, whatever follows it (an adapter message, a dropped
  option's notice, whole turns): that is the current session (#1139). It drives nothing else: phase, deferral and action rows come
  from the transcript tail, attached after the start as before; permission
  dialogs and questions come only from live ACP requests; a held message is not sent by a
  history item. A failed start shows "The session did not start.", the
  reason, and "Use Restart harness to try again." A folder trust refusal
  shows the trust card instead (see "The trust card" below).
  The transcript opens at the bottom and follows new content until the user
  scrolls away; "↓ latest" or scrolling to the bottom resumes it. Content that grows
  by itself never stops it (`followsAfterScroll` in `layout.ts`).
- **Permission dock** (`PermissionDock.tsx`): the open dialogs, with one
  button per option the dialog offers.
- **Question dock** (`QuestionDock.tsx`, `QuestionStep.tsx`): below the
  permission dock, above the prompt box. It shows the oldest open question
  call and counts the others ("+N more waiting"). A call's questions come one
  at a time (Back, Next, Submit, Decline). Submit needs every question
  answered, by a pick or typed text. Clicking a selected single-choice option,
  or pressing Space on it, clears it. A half-finished answer is kept in the
  view's memory, per harness and question (`questionDraft.ts`, at most 32): it
  survives switching rooms, not a window reload. The agent's text is rendered as plain text. While a
  question is open the prompt box says "waiting on the question above".
- **Prompt box** (`PromptBox.tsx`): type and hold. Enter during a turn does
  not interrupt it: the message is held and sent when the turn ends. Cancel
  or Esc (while a turn runs and no completion list is open) asks the session
  to stop the turn (`cancelTurn`). Images can be pasted into it (see
  "Pasting an image"). A held message goes back to the draft,
  with its images and a notice, when its turn was cancelled or the session was stopped
  ("session ended"). That also holds when the session died, although its turn
  ends with `error` first: a send already under way that is then refused
  returns to the draft too, so a held message is never sent by itself after a
  restart. A send the view cannot make (no session, or the session has ended)
  keeps the message as a draft.

```mermaid
flowchart LR
    SS["daemon stream: structured attach"] --> SUB["subscribeStructured"]
    SUB --> HK["useStructuredTranscript: applyItem once per frame"]
    HK --> RD["transcript.ts reducer state"]
    RD --> TV["transcript: history, live turns, start failure"]
    RD --> HD["header: context meter"]
    RD -->|"config_option_update"| PK["mode and model pickers"]
    PK -.->|"setConfigOption"| DM
    PEV["event skein://structured-permissions"] -.-> DK["permission dock"]
    DK -.->|"permissions, permissionAnswer"| DM["daemon"]
    QEV["event skein://structured-questions"] -.-> QD["question dock"]
    QD -.->|"questions, questionAnswer"| DM
    PB["prompt box"] -->|"Enter, no turn active"| SP["sendPrompt: harness_send_prompt"]
    PB -->|"Enter mid-turn"| HOLD["held message: usePromptHold"]
    RD -->|"turn_ended, ended"| HOLD
    HOLD --> SP
    SP --> GATE["daemon send gate"]
    GATE -.->|"refused: retry at waiting or idle"| HOLD
    PB -.->|"Cancel, Esc: cancelTurn"| DM
```

Caption: how the view consumes the stream and where its inputs go. Renders
this section and the files named in it; non-normative, the text is
authoritative. Dotted edges are the side channels: the docks' pulls of
dialogs and questions and their answers, the gate's refusal and retry, the
Cancel push and a
picker's `setConfigOption` (its confirmation returns on the stream);
solid edges are the stream and the prompt path.

1. `useStructuredTranscript` subscribes with `subscribeStructured` and
   applies the items to the reducer in `transcript.ts`, batched to one
   render per animation frame. The reducer resets on `attached` and on
   `started` (the rule in "What a client sees"), and tells replayed items
   from live ones by the `live` marker. Between `skein_history_begin` and
   `skein_history_end` it starts no turn and stamps no time
   (`transcriptEntries.ts`, `skeinTags.ts`); `skein_start_failed` sets the
   failure banner, which `started` clears.
2. The transcript and the header both read that reducer state; the header's
   context meter is the last `usage_update`.
3. Neither dock reads from the stream. On mount, and on each
   `skein://structured-permissions` event for its harness, the permission dock
   asks `permissions` for the list; a button press sends `permissionAnswer`.
   The question dock does the same with `skein://structured-questions`,
   `questions` and `questionAnswer`, so an open question survives a view
   reload. The stream's permission and question items only place the rows in
   the transcript (`transcriptDialogs.ts`): a question's row reads "waiting for
   you", then "answered", "declined" or "withdrawn".
4. The prompt box sends through `sendPrompt` (`harness_send_prompt`), the
   daemon's one deliverer, so the send gate applies. When the turn is over
   (`turn_ended`) a held message is sent; if the gate refuses, it stays
   queued with the reason and is retried when the phase becomes `waiting`
   or `idle`. When the session ends, a held message returns to the draft
   instead and is not retried.

### The trust card

When the `skein_start_failed` item has a trust code, the transcript shows
`TrustCard.tsx` instead of the failure banner (#1120). `TrustBrings.tsx` draws
the list and `trustCard.ts` decides the buttons and the wording.

- "Trust and start" is never focused by default and has no shortcut.
- "Not now" collapses the card to one line with a "Review" button. It sends
  nothing.
- A `changed` refusal reads the list again.
- When the report says the folder is already trusted, the button reads
  "Start". The accept then stores nothing and only starts the harness.
- A `not_storable` refusal removes the yes button. The card does not offer
  "Trust and start" again until the view attaches again.
- After `start_failed` there is nothing left to answer. A new start failure
  without a code shows the ordinary banner.

The wrappers are `readFolderTrust` and `acceptFolderTrust` (`api.ts`), over
the Tauri commands `structured_folder_trust` and
`structured_folder_trust_accept`.

### Switching in the app

```mermaid
sequenceDiagram
    participant U as User
    participant V as App view
    participant D as skeind
    U->>V: palette item or header button
    V->>D: rooms execute: setHarnessFrontEnd
    D->>D: record saved, reconcile sees the change
    D->>D: stop the old front end
    D->>D: start the other on the same Claude session
    D-->>V: rooms-changed with the new frontEnd
    V->>V: pane unmounts one view, mounts the other
```

Caption: the mode switch from the app. Renders "Switching a harness" and
"Stop, restart, switch"; non-normative, the text is authoritative.

The palette items (`paletteItems.ts`) and the header button call
`setHarnessFrontEnd` (`useSetFrontEnd.ts`), which sends the room command. The
palette has no confirm step, so while a turn is active (phase `running` or
`permission`) its
labels end in "— interrupts the running turn"; the header button shows its
inline warning strip first. The
daemon stops the running front end and starts the other on the same Claude
session. The pane follows the record's `frontEnd` from `rooms-changed`, so
it swaps views by itself: `HarnessPaneBody.tsx` renders `StructuredView` for
`structured` and the terminal otherwise, and the unmounting view detaches.

Limits of the view itself:

- Replayed items carry no timestamps, so the time column is blank for them;
  a turn's duration is shown only for turns seen live. After a page reload a
  turn seen live before it is a replayed item, shown without times.
- The history display and the failed-start banner were run live in the app
  (see "What was checked"); a permission dialog during those runs, a history
  larger than the log cap (unit-tested only) and thinking in history were not
  exercised.
- The adapter sends no `terminal` content for Bash. Output arrives as a text
  content block (a `console` fence) on completion, in `rawOutput`, and in
  `_meta.claudeCode.toolResponse` (`stdout`, `stderr`); the view shows it on
  expand (`toolPayload.ts` prefers `toolResponse`, then `rawOutput`;
  `layout.ts`). A `terminal` content item (none seen from this adapter)
  would show only its id.
- `session_info_update` is sent every session and is not rendered
  (`QUIET_UNKNOWN_TAGS` in `transcript.ts`); any other unknown tag renders a
  row with its raw JSON on expand. `config_option_update` is modelled and
  feeds the pickers; it has no transcript row.
- A permission marker cannot say which option was chosen:
  `permission_resolved` carries only the `requestId`.
- A picked model is saved on the harness; a picked mode is not. See "Saved
  options".

### Mode and model pickers (#947)

The header has two pickers, mode then model (`OptionPicker.tsx`, data from
`sessionOptions.ts`). A session's options are ACP `configOptions`. The
adapter lists model, effort, fast, ultracode, mode and agent. The permission
mode is the entry with id `mode`.

1. The pickers show the adapter's list and the current value from the
   stream. The reducer replaces the whole list on each `config_option_update`
   and patches the mode value on `current_mode_update`.
2. A pick sends `setStructuredConfigOption` (`api.ts`, the Tauri command
   `structured_set_config_option`). The label does not change on the pick. It
   changes when the stream confirms it.
3. A refusal shows inline next to the picker.
4. All five modes are offered. "Bypass permissions" is drawn in the warning
   style. Auto and Bypass permissions skip the permission dialogs Skein
   shows; that is the user's explicit pick.
5. Effort, fast and ultracode are in the list but have no control yet.

At each session start, new or resumed, the daemon logs one
`config_option_update` right after `started`, built from the start reply and,
for saved options, from the adapter's replies to them, before any other
update, so a late attach gets it from the replay log. The start forces mode
`default` ("Manual") before that, and the snapshot shows it.

### Saved options (#963)

A resumed session does not bring back its model or effort by itself (see "What
was checked"), so skeind keeps them on the harness record, in
`sessionOptions` (option id to value; absent means none). The rules
(`harness_runner/structured_options.rs`):

1. Only `model` and `effort` are saved. Fast and ultracode last for the
   session. The permission mode is never saved, and every start still forces
   Manual. The agent stays with the record's `agent` field.
2. The field is daemon-owned. A harness patch that names it is refused
   (`owned_field`), and it is cleared on a new record a client sends.
3. A pick is saved after the adapter confirms `setConfigOption`, and the
   confirmed value is what is written.
4. A pick equal to the value the session started with (the start reply's,
   before Skein set anything) removes the saved value, so the harness follows
   the adapter's default again.
5. Every session start, new or resumed (Restart harness, a skeind restart,
   reopening a room), sets the saved model and then the saved effort. The record
   is read just before this. A value the session is already on is not sent.
6. A saved value whose option the session does not list at all (a saved effort
   on a model with no effort option, say) is kept. Nothing is sent and there is
   no notice. It is set again at a start where the option is listed.
7. A saved value is dropped when the option is listed but the value is not among
   its values, when the adapter refuses it (a JSON-RPC error), or when its
   reply does not show it as the current value. It is removed from the record,
   unless the record has changed since the start read it, and the stream gets a
   `skein_option_dropped` notice.
8. A transport error or a timeout keeps the saved value. It also ends the
   re-apply: the remaining saved options are kept and nothing more is sent, so
   an adapter that does not answer costs one request timeout (30 s), not one per
   option. It is logged as a warning and the view shows nothing.
9. None of these fails the start.
10. Confirmed values win over the adapter's own option updates. For each running
    session skeind keeps the model and effort values the adapter confirmed in
    the reply to a set request made in this session: the re-apply, or a pick. A
    later pick's reply refreshes the ones already kept. Each
    `config_option_update` from the adapter gets them laid over it before it is
    logged or sent on, as long as the option still lists the value. A value
    the adapter has not confirmed in a set reply stays as it sent it. At a start, a saved
    value the reply to an earlier set already shows counts as confirmed. A pick
    that gets no answer forgets the confirmed value of that option.
11. Picks on one harness run one at a time. One lock per session covers the set
    request, the save and the publish, so the record and the stream agree.
    Restart and stop do not wait for it.

## The `structured` requests

Twelve requests in the group `structured`. The two question requests are part
of `PROTO_VERSION` 18, the four folder trust requests of 17, the other six of
11. They are not agent verbs: an agent cannot answer its own dialog or
question, trust a folder or edit the trusted folders, and the agent API has no
route for any of these. Errors read
`<code>: <sentence>`.

`attach` opens the harness's update stream (a streaming request,
`StreamKind::Structured`) and replies `{"attachId":n}`; the items are
described in "Session updates stream":

```json
{"group":"structured","request":{"type":"attach","harnessId":"<id>"}}
```

`detach` closes the stream an attach opened and replies null, also for an
attach id that no longer exists:

```json
{"group":"structured","request":{"type":"detach","harnessId":"<id>","attachId":1}}
```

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

- `attach`, `permissions`, `permissionAnswer`, `cancelTurn`:
  `unknown_harness`, `not_structured`. `detach` checks neither. The two
  question requests have their own list below.
- `permissionAnswer` only: `unknown_request` (no such pending dialog),
  `invalid_option` (not one the dialog offered).
- `permissionAnswer` and `cancelTurn`: `not_running`, `send_failed`.

An answer that loses a race with another answer, or with the agent
withdrawing the dialog, gets `unknown_request`.

`questions` lists the open questions of one harness, oldest first:

```json
{"group":"structured","request":{"type":"questions","harnessId":"<id>"}}
```

Without `harnessId` it lists every open question on the daemon, ordered by
`openedAtMs` then `id`, so a client with no harness view open (a phone after a
reconnect) finds every waiting question with one call:

```json
{"group":"structured","request":{"type":"questions"}}
```

A local client sees them all. A paired remote device sees those of rooms whose
folder is inside its remote scope; a room that is gone or has no usable folder
is left out. The per-harness form claims no folder scope, like the permission
pair. A linked (peer) daemon is refused the whole group.

Each entry (`PendingQuestion`) is one tool call's questions:

```json
{"id":"q_0123456789abcdef0123456789abcdef","harnessId":"h","roomId":"r","toolCallId":"tc","agentId":"abc","agentType":"explore","openedAtMs":1700000000000,"questions":[{"header":"Store","question":"Where?","multiSelect":true,"options":[{"label":"Own","description":"A new store","preview":"mod questions;"}]}]}
```

- `id`: made by the daemon, `q_` and 32 hex characters (128 random bits). It is
  unique for the daemon's life, never reused and safe in a URL. It is an
  address, never a credential.
- `harnessId`, `roomId`: where the question is open.
- `agentId`, `agentType`: absent. The form request names no parent tool use, so
  Skein never sets them.
- `questions`: each a `QuestionItem` with `question`, `multiSelect`, `options`
  and, when given, `header`. Each option (`QuestionOption`) has `label` and,
  when given, `description` and `preview`.

`questionAnswer` answers or declines one, named by its `id`. The reply is null:

```json
{"group":"structured","request":{"type":"questionAnswer","harnessId":"h","questionId":"q_0123456789abcdef0123456789abcdef","outcome":{"outcome":"answered","answers":[{"selected":["A","B"]},{"selected":[],"text":"neither"}]}}}
```

```json
{"group":"structured","request":{"type":"questionAnswer","harnessId":"h","questionId":"q_0123456789abcdef0123456789abcdef","outcome":{"outcome":"declined"}}}
```

However a question closes, the stream says so:

```json
{"sessionUpdate":"question_resolved","id":"q_0123456789abcdef0123456789abcdef","outcome":"answered"}
```

`outcome` is `answered`, `declined` or `withdrawn`. `withdrawn` covers the
adapter's `$/cancel_request`, Skein's turn cancel, the session ending and the
harness being stopped.

The outcome is a `QuestionAnswer`. `answered` carries one `QuestionReply` per
question, in order: `selected` (labels, may be left out) and optionally `text`.
The rules:

- A label must be one the question offered, and appear once. A single choice
  takes at most one.
- Typed text alone is the answer. On a single choice, a pick plus text sends
  the pick as the answer and the text as a note (the adapter's rule). Text of
  only whitespace is not sent.
- A question may be left blank: it goes to the adapter as unanswered.
- Typed text over 16 KiB is refused, not cut.
- On `declined` Claude continues, and is told the user did not answer.

Error codes of the two question requests:

- Both: `unknown_harness`, `not_structured`.
- `questionAnswer` only:
  - `unknown_request` (`no such pending question`): an id never seen or one
    of another harness, or, rarely, the adapter withdrew the question while
    the answer was being sent.
  - `already_answered` (`that question was already answered or closed`): a
    second or late answer, also after the session ended or restarted. Skein
    remembers the last 64 closed ids of each harness, oldest dropped, for as
    long as the daemon runs.
  - `invalid_answer`: the answers break a rule above. The question stays open.
  - `not_running`: the session is gone.
  - `send_failed`: the session is up but the reply could not be sent. The
    question stays open.

`setConfigOption` sets one session option, such as the model or the
permission mode (#947). `configId` is an option id from the
`config_option_update` list, `value` one of its values. The reply is null:

```json
{"group":"structured","request":{"type":"setConfigOption","harnessId":"<id>","configId":"model","value":"<value>"}}
```

The daemon refuses `agent` (the harness record owns it), sends
`session/set_config_option` and publishes the reply's option list into the
stream as a `config_option_update`. That item is the confirmation every view
follows. The adapter sends no notification for a model change, so the reply
is the only source. A mode change set this way also sends
`current_mode_update`. Skein does not validate values; the adapter is the
authority. A confirmed pick of `model` or `effort` is also saved on the harness
record, and the values in the reply win over later updates from the adapter
(see "Saved options"). Requests for one harness run one at a time: the next is
sent only after the earlier one has been saved and published.

Error codes of `setConfigOption`: `unknown_harness`, `not_structured`,
`owned_option` (the id is `agent`), `rejected: <adapter message>` (for
example an unknown value), `not_running` (also when the request finds Claude
Code gone, which ends the session), `send_failed`.

```mermaid
sequenceDiagram
    participant V as View picker
    participant F as App forwarder
    participant D as skeind
    participant A as claude-agent-acp
    participant O as Every attached view
    V->>F: pick a value, setStructuredConfigOption
    F->>D: structured setConfigOption
    D->>A: session/set_config_option
    A-->>D: reply with the full option list
    D->>D: save a model or effort pick on the record
    D->>D: publish config_option_update, seq assigned
    D-->>F: reply null
    D-->>O: config_option_update on the stream
    O->>O: picker label changes
```

Caption: how one option change is confirmed. Renders "The `structured`
requests" and "Session updates stream"; non-normative, the text is
authoritative. The picker label changes only on the last step, from the
stream, not on the reply to the request.

The event `skein://structured-permissions` says that a harness's dialogs
changed: `{"harnessId":"..","roomId":"..","pending":N}`, plus the usual
event seq. It never carries titles or content: those travel only in the
reply to `permissions`.

The event `skein://structured-questions` does the same for questions, with the
same payload `{"harnessId":"..","roomId":"..","pending":N}`. Question text and
options travel only in the reply to `questions` and in the `question_request`
stream item.

`folderTrust` says whether the folder of a harness is trusted and, if not,
what it would bring (#1120, see "Folder trust"):

```json
{"group":"structured","request":{"type":"folderTrust","harnessId":"<id>"}}
```

The reply is a `FolderTrustReport`
(`crates/skein-proto/src/folder_trust.rs`):

```json
{"state":"untrusted","folder":"<folder>","coversWorktrees":true,"brings":[{"kind":"mcpServers","total":1,"items":[{"label":"<name>","detail":"<command>","source":".mcp.json"}]}],"uninspected":["<file>: too large"],"token":"<token>"}
```

- `state`: `trusted`, `untrusted` or `unreadable`.
- `trustedBy`: `claude` or `skein`, only when trusted.
- `folder`: the folder a yes would trust. `coversWorktrees`: it is in a git
  repository.
- `reason`: why the state is `unreadable`.
- `brings`: the groups that have items. `kind` is `hooks`, `mcpServers`,
  `helpers`, `env`, `preApproved`, `plugins` or `other`; `total` counts all
  found; an item has `label`, `source` and sometimes `detail`.
- `uninspected`: what exists but was not inspected.
- `token`: what an accept sends back.

A trusted folder is not inspected: `brings` and `uninspected` are empty and
`token` is empty.

`folderTrustAccept` trusts the folder and starts the harness. The reply is
null:

```json
{"group":"structured","request":{"type":"folderTrustAccept","harnessId":"<id>","token":"<token>"}}
```

Error codes:

- Both: `unknown_harness`, `not_structured`, `folder_missing`, `store_failed`.
- `folderTrustAccept` only: `changed` (the token no longer matches),
  `not_storable` (the folder would cover too much), `start_failed` (the yes is
  stored, but the session did not start).

For a remote origin both requests also pass the remote scope gate on the
harness's start folder (`Claim::HarnessFolder`), which can refuse them with its
codes, among them `outside_remote_scope` and `trust_out_of_scope`. The other
`structured` requests claim no folder.

`trustedFolders` lists Skein's own trust record (#1134, see "Seeing and
removing trusted folders"). It takes no harness id:

```json
{"group":"structured","request":{"type":"trustedFolders"}}
```

The reply is `TrustedFolders`, oldest first:

```json
{"folders":[{"key":"<key>","folder":"<folder>","trustedAtMs":0,"origin":"local"}],"hidden":0}
```

- `key`: names the entry in a removal. Opaque to the client.
- `folder`: the folder, cleaned for display.
- `origin`: `local` or `remote`, the kind of client that answered.
- `hidden`: entries left out because they are outside a remote client's scope.
  Always 0 for a local client.

`trustedFolderRemove` removes one entry. It takes the `key` from the list and
no harness id. The reply is null:

```json
{"group":"structured","request":{"type":"trustedFolderRemove","key":"<key>"}}
```

Error codes:

- Both: `store_failed`.
- `trustedFolderRemove` only: `unknown_folder` (no such entry, or one outside a
  remote client's scope).

Neither claims a path at the remote gate. The handler filters the entries by
the scope (`dispatch/trusted_folders.rs`).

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
  The adapter itself was run through its npm `.cmd` shim. An npm-installed
  `claude.cmd` as the Claude executable fails (`spawn EINVAL` at
  `session/new`), which is why skeind resolves the shim to its `claude.exe`
  (#959).

On Windows, 2026-12-23, adapter 0.117.0:

- `session/new`, `session/load` and `session/resume` were run live and gave
  field-identical replies. A wrong agent name was reported back as
  `default`, which the agent check catches. An unknown session id was refused
  with JSON-RPC error -32002.
- Switching an exited terminal harness to structured, and Restart harness on
  it, were run live; the session started in about 1.3 s.
- A structured start in a folder Claude does not trust showed no trust
  prompt, and the folder's hooks, `env` settings and `.mcp.json` server ran.
  This is why skeind now checks trust itself (see "Folder trust").
- In an isolated dev build of the app: Restart harness, a page reload, a
  switch to terminal and back, and a daemon stop and start each brought the
  conversation back as history with its divider, the prompt box usable and the
  phase going `spawning` to `waiting` without `running`. A prompt after the
  history ran as a normal turn. The replay added no activity rows, badge or
  toast (one `bridge_status` row came from the start itself). Starts that
  loaded a short conversation took 1.2 to 1.4 s, against about 1.1 s for a new
  session.
- A failed start (adapter path missing) showed "The session did not start."
  with the reason and no local path, logged one warn line per attempt and left
  the phase `exited`. It was kept across a reload and a daemon restart and
  cleared by the next good start.
- Switching an exited terminal harness to structured and restarting it worked
  on this build.
- Not exercised live: a permission dialog during these runs, a history larger
  than the log cap (unit-tested only), and thinking in history.

On Windows 11, 2026-12-24, an isolated dev build, adapter 0.117.0 and Claude
Code 2.1.357, in a throwaway repository with a harmless `SessionStart` hook, an
`env` entry, a pre-approved rule and a `.mcp.json` server. Each was checked
once:

- The trust card appeared instead of the failure banner and listed the hook,
  the server, the variable name and the rule. The `env` value and the MCP
  server's `env` value appeared neither on the page nor in the logs.
- "Trust and start" was not focused, and Enter in the prompt box did not answer.
- "Not now" left the start refused: nothing was stored and the hook did not run.
- A settings change while the card was open was refused as changed, and the
  list was read again.
- A yes started the session, the hook ran and one record was stored with origin
  `local`. A prompt got a reply. Claude Code's own config got no entry for the
  folder.
- Restart harness, and a room on a subfolder, started with no card.
- A start made to fail after a yes showed the ordinary failure and kept the yes.
- Not checked live: a remote host, macOS, Linux.

On Windows 11, 2026-12-24, adapter 0.117.0 and Claude Code 2.1.357, the adapter
driven directly over stdio: three sessions with one prompt each, each loaded and
resumed in a fresh adapter process (#963).

- `session/load` and `session/resume` both restored only the mode. Model, effort
  and ultracode came back as the `session/new` defaults, although the transcript
  rows record the model and effort that were used.
- The list of model values was the same for new, load and resume.
- Setting model, effort, fast or ultracode sent no notification; the reply is
  the confirmation. Setting the mode sent `current_mode_update`.
- An unknown value was refused with -32602 ("Invalid value for config option
  ...") and the session kept working.
- `fast` is listed only once a model that offers it is picked. On one model the
  adapter accepted fast=on and the turn failed with an API 400. On another the
  turn ran and the account turned fast off again with a `config_option_update`.
- In the dev build, the same day: after a resumed start the adapter sent its
  own `config_option_update` with the launch defaults a little after the start,
  while prompts ran on the saved model and effort. Without the overlay the
  picker showed the default, and picking the default sent nothing.
- Built-result check, an isolated dev build, each step run once: a picked model
  and effort were saved, and mode and ultracode picks were not. After Restart
  harness, a daemon stop and start, and archive and reopen, every
  `config_option_update` showed the saved values, the picker showed the saved
  model and the mode was Manual. A prompt after a resume ran on the saved model
  and effort. Picking the launch default removed the saved model. A saved model
  the adapter does not know gave the notice row, a working session and a record
  without it. A harness that never had a pick got no saved options and no notice.
  Replies to later mode, ultracode and effort picks carried the true model and
  effort, not the launch defaults. Re-applying two options added about 60 to
  75 ms to a start.
- Not checked live: macOS, Linux, a remote host, a real fast turn, two views
  picking at once, an adapter that does not answer.

On Linux, 2026-12-27 (#961): Debian 13 on x86-64, kernel 6.12, Node 24.24.0,
adapter 0.117.0 found on `PATH`, Claude Code 2.1.358, model Haiku 5.5, skeind
built from 96b22ae. An isolated skeind was driven over its socket with real
sessions. Most steps were run once:

- `cargo test -p skein-daemon structured` (424 passed, one ignored) and
  `cargo test -p skein-procprio` (9 passed), among them the Unix-only tests that
  a child outliving the adapter, or its group leader, is ended.
- Start: about 0.8 s. An untrusted repository was refused, and a yes started the
  session. A plain folder under a folder Claude Code trusts read as trusted by
  `claude`.
- A plain turn; a Bash call with its output; a permission dialog allowed and one
  rejected (phase `permission`, the file written only after the yes); cancel
  during `sleep 120`, which ended the turn in about 0.5 s and the command too.
- Open in terminal and back: the terminal ran `claude --resume` with the same
  session id and knew a word given in the structured session. After the switch
  back, the structured session also knew a word given in the terminal.
- Closing a harness while Bash ran `sleep 300`: the adapter, Claude Code, the
  shell and the `sleep` were all gone in about 2 s. The same held with Claude Code
  suspended (SIGSTOP) just before the close, but it was awake again during the
  close, so this does not cover a Claude Code that hangs.
- SIGKILL on the adapter alone: the same processes were gone in about 2 s, and the
  phase read `exited`. The stream's `ended` reason was `disconnected`, not
  `exited`, for SIGKILL and for SIGTERM.
- SIGTERM on skeind: exit code 0 and no adapter or Claude Code left. The next
  start resumed the same session, with its saved model.
- A user-level named agent: the start, Restart harness, and the terminal and
  back all ran Claude Code with that agent, on the same session. An unknown agent
  name failed the start with the message in "Agent selection".
- A `structuredAdapterPath` naming a file that does not exist gave the
  failure message with the install command, and phase `exited`.
- SIGKILL on Claude Code alone: the build of that commit did not notice. For
  how skeind notices it, see "When the agent is gone".
- The real `StructuredView` of the same commit (so before #1152) in headless
  Chrome 159, on a test page that stood in for the app shell and the Tauri
  commands: pickers, a prompt with its streamed
  reply, a Bash call, the permission dock, Cancel, the header's switch to
  terminal, history after the switch back, and the trust card with "Trust and
  start" all worked. Three display problems are in #1151.
- Not checked: the Linux desktop app (its shell, its WebKitGTK webview, its
  Tauri commands), a remote host, macOS, a Claude Code that hangs, a
  subagent's dialog, a background task, mail as a prompt.

On Linux, 2026-12-27, adapter 0.117.0, Claude Code 2.1.358:

- An adapter killed mid-tool, 10 times with SIGKILL and 5 times with SIGTERM,
  gave one `turn_ended` (`error` / `cancelled`) and then `ended`
  `disconnected` within 20 ms, with none of its child processes left. Restart
  harness resumed the same session.
- With the Claude projects folder unreadable, the start loaded the stored
  session and kept its id. A stored id that exists nowhere failed the start
  with -32002 and was kept.

On 2026-12-28, adapter 0.117.0, questions (#1169):

- The real adapter driven over stdio by a throwaway script: a single choice, a
  multi-select with typed text, two questions in one call, a typed answer only,
  decline, cancel, and a turn cancel with a question open. There the adapter
  sent `$/cancel_request` about 10 ms after `session/cancel`, dropped a late
  reply, and the session kept working. A control with no capability declared got
  no form, and Claude reported the tool as disabled. These ran in permission
  mode `auto`.
- A first run of Skein's daemon, in an isolated profile on Linux, driven over
  its local socket by a throwaway client, with the real adapter. It used an
  earlier wire shape, where an answer named the adapter's request id, and ran
  before the rule that a dialog the adapter opened holds the phase.
- A second daemon run the same day, on the final shape, set up the same way, in
  permission mode `default` (Manual) with the default model:
  - A question was listed per harness and host-wide with `id` (`q_` and 32 hex
    characters), `harnessId` and `roomId`, and no `requestId`; it was answered
    by `questionId`. The stream carried the outcomes `answered`, `declined` and
    `withdrawn`.
  - A single choice; two questions with a multi-select, two picks and typed
    text; decline; turn cancel. Claude understood each correctly.
  - `already_answered: that question was already answered or closed` for a
    second answer, and for a late answer after a turn cancel, a harness stop and
    a restart. `unknown_request: no such pending question` for an id never
    issued and for one harness's question id sent with another harness.
    `invalid_answer: Question 1 has a selection that is not one of its options.`,
    with the question left open.
  - A prompt sent while a question was open was refused with the code
    `permission` ("the harness is waiting on a permission dialog") and never
    ran. Prompts ran again afterwards. The wording for a question was corrected
    after this run and is covered by tests.
  - With a question open in each of two harnesses, the host-wide list held both
    in `openedAtMs` order, with the right harness and room ids.
  - A question left open for 40 s, while a background subagent's tool result
    arrived, kept the phase at `permission` with the question marking on every
    one-second poll.
  - After an answer, a decline and a turn cancel the harness reached `waiting`
    within about 0.05 s of the turn's end.
  - A harness stopped with a question open: `withdrawn`, both lists empty, and
    after a restart a new question got a new id.
  - A permission dialog for a Bash command writing a file (a plain `echo` was
    allowed without one, even in Manual mode) was answered with allow-once. In a
    second turn it was cancelled: the adapter withdrew the dialog, the list
    emptied and the harness reached `waiting`.
  - No question text, option, description or typed answer was in the daemon's
    logs (question ids are).
- Not checked live: the view's question dock and transcript rows in a running
  app (including clearing a single-choice pick by click or Space); a room on a
  remote host end to end, and the host-wide list's scope filter for a paired
  device (both covered by tests); Windows and macOS; a subagent's own question;
  an MCP server's form (`form_declined` is covered by tests); a single-choice
  pick plus typed text; the release to `waiting` for a turn that ended while a
  dialog was still open (added after the run, covered by tests).

Images in a prompt (#1170), on Linux, 2026-12-29, adapter 0.117.0, Claude Code
2.1.358, model Haiku:

- skeind in an isolated profile, driven by a throwaway client, over its local
  socket and as a paired device over TLS and WebSocket (loopback, not a second
  machine). Each image held a random code that Claude had to read back.
  - A PNG with text over both connections; over the remote one also JPEG, GIF,
    WebP and an image without text. Claude read the codes. A few came back with
    one look-alike character wrong, and were exact with a clearer alphabet.
  - Five images of 4.5 MB base64 each over the remote connection: the send was
    answered after 1 to 3 s.
  - Six images, `image/bmp` and an image over the size limit were refused with
    their messages, and the session kept working.
  - After a stop and a resume, 27 replayed images carried `size` and no data,
    the whole log was 29 kB and `truncated` was false. All chunks of one prompt
    came directly after each other with the same `messageId`; the live echo has
    none.
  - With the adapter stopped (SIGSTOP) and five large images sent to it, the send
    was answered after 1.3 s and a second structured harness kept answering.
    After SIGCONT the first turn finished.
- The real prompt box in headless Chrome 159 on a test page with stubbed Tauri
  commands: pasting a PNG and a text with Ctrl+V; the other types, refusals and
  corrupt files with a synthetic paste event; scaling; the five-image limit;
  removing one; the held message in each way it returns to the draft.
- Not checked live: pasting in the app itself, so WebView2, WKWebView and
  WebKitGTK with a real screenshot tool; a remote host on another machine.

## Limits

- The view's own limits are listed under "The structured view".
- A room whose folder is the home directory cannot use structured mode:
  Claude Code never stores trust for the home directory itself, and Skein
  refuses to (`not_storable`). The same refusal applies when the folder a yes
  would trust is the home directory or above, such as a repository rooted
  there. "Home directory" means both the session's and the daemon user's (see
  "Folder trust").
- The card offers a yes or nothing. Starting a session without the folder's
  own settings (the adapter's `settingSources` option), as a third choice, is a
  possible follow-up.
- The trust record's shape belongs to Claude Code. A change there could make
  Skein read a trusted folder as untrusted; the card is then the way through.
- macOS: it is not verified whether Claude Code stores non-ASCII folder names
  in a different Unicode form than the file system returns. If it does, the
  #1094 check could read a trusted folder as untrusted, and the card is then
  the way through. This is left as it is on purpose.
- Windows only: the #1094 check can be led to a network share by a link in a
  folder from an unpacked archive. The search for the repository root does not
  follow a `.git` entry that is a link. Paths read from git's own files
  (`gitdir`, `commondir`) are refused by their text only, so a link on disk
  that resolves to a share can still be followed (#1132). The card's inspection
  never enters links.
- A refused start is not retried by itself. Accepting the trust card starts its
  own harness; otherwise restart the harness, or switch the front end again.
- If the start after a yes fails for another reason, the pane shows the
  ordinary start failure with its reason and the pointer to Restart harness.
  The yes stays stored, and the pane does not say so separately.
- The update log holds the current session, with a resumed conversation's
  replayed history, up to 4 MiB. History beyond that is not shown (#946).
- A resume of a long conversation waits for the whole replay inside the
  start: the load can hold the harness's start for up to 180 s (the earlier
  resume call had 60 s). Closing the harness or stopping the daemon waits for
  it too. A start made by the reconcile (a switch, a restart) runs on the
  daemon's one start worker, so it also holds up the other starts queued
  there.
- Tool output in history comes from `rawOutput`:
  `_meta.claudeCode.toolResponse` is not replayed.
- Thinking in replayed history was not observed.
- Only the model and the effort are saved (see "Saved options"). Fast and
  ultracode are not. Every session start returns to mode Manual.
- A saved effort stays saved, without a notice, while the model in use offers
  no effort option. Nothing is sent for it.
- The saved options are set inside the start, one request per option. An adapter
  that does not answer holds the start for one request timeout (30 s); the
  remaining options are not sent.
- A saved pick is written by the debounced room write (500 ms, at most 2 s), so
  a daemon killed in that window loses it.
- A model pick that gets no answer forgets only the confirmed model. If the
  adapter did apply it and that changed the effort, its later updates still
  show the earlier confirmed effort until the next answered pick or session
  start.
- After a resumed start the adapter was observed to send its own
  `config_option_update` with the launch defaults. skeind lays the confirmed
  model and effort over it (see "Saved options"). So if the adapter itself
  really changes the model or effort after a set in the same session (through a
  slash command typed as a prompt, say), the view keeps showing the confirmed
  value until the next pick or session start.
- Effort, fast and ultracode reach the view and can be set through
  `setConfigOption`, but the view has no control for them yet.
- A structured start was measured on 2026-12-15 (Windows 11,
  claude-agent-acp 0.117.0) at 1.7 to 2.8 s: version check about 0.5 s,
  initialize 0.5 to 0.9 s, session open 0.7 to 1.1 s. skeind logs the time of each phase for every start
  (`structured: start finished ... phases=...`) and warns `structured: slow
  start` above 10 s. The 70 s first start seen in the live check (#956) was
  not the start itself: the daemon's worker, which alone starts a harness a
  view did not ask for (a switch to structured, a restart), was never armed
  when skeind booted with no rooms, so nothing started until some later
  rooms load. A boot load that returns no rooms now arms it too.
- A prompt sent before the session is ready is refused with the code
  `notReady` and "this harness's session isn't ready yet". Nothing is sent
  to the adapter or logged to the update stream, and skeind does not hold it
  and send it when the session comes up: the view keeps the message as a draft
  and the user sends it again.
- After a failed start the phase reads `exited`. The reason is in the
  daemon log, on the harness's update stream (the view shows it) and in the
  reply to a view that asks for the harness.
- On macOS and Linux, leftovers of an adapter that exited are ended at the
  reap, by process group (#959). A descendant that left the group or session
  is not reached. The PTY path is unchanged and still does not chase the
  leftovers of a harness that exited by itself. On Windows the job object
  ends the whole tree at the stop.
- The leftover cleanup was written and tested on Linux. It was not run on
  macOS.
- On Windows only a shim that starts a native `claude.exe` is resolved. A
  shim whose target is not one (an old npm release that runs a `.js` through
  node) is left as it is, a warning is logged and the session start is
  expected to fail. PTY harnesses resolve `claude` as before.
- The structured start was run live on Windows and Linux, not on macOS. On Linux
  the view was run in headless Chrome only, not in the desktop app.
- A Claude Code that hangs without dying is not detected.
- While the session check stays unknown, a conversation that is really gone
  keeps failing the start: the stored id is loaded and refused each time.
- Read from the adapter's source and not run: a Claude Code stream that ends
  without the adapter classing it as a process death still answers `open`, and
  is caught only at the next prompt.
- The agent-gone wording is upstream's and may change with an adapter version.
  The `-32002` code and the probe do not depend on it.
- A death while idle is seen up to one probe interval late.
- Bash commands that Claude Code started survive its death and a Restart
  harness, because it runs them in a session of their own. PTY mode is the
  same.
- Detection of a dead Claude Code was measured on Linux only, not on Windows or
  macOS.
- The "delegating" display for a background subagent was not exercised live;
  the deferral itself was, with a background task.
- The plan-usage status line is not applied in structured mode.
- A plugin-provided agent name was not run.
- Adapter turns write no `cost-state` and no `turn_duration` rows. The
  per-response usage and per-turn cost rows are present.
- A permission dialog's tool name is only what the request carries in
  `toolCall._meta.claudeCode.toolName`. Adapter 0.117.0 was observed to send a
  Bash request without it: the dialog had no `toolName` and the phase showed no
  permission tool.
- A question is not attributed to a subagent: `agentId` and `agentType` are
  never set, and the dock reads "main session".
- Forms other than questions are declined, so an MCP tool that needs a form
  fails.
- A question has no timeout: it stays open until it is answered, the adapter
  withdraws it, the turn is cancelled or the session ends.
- A question that opens while a permission dialog is already showing raises no
  second notification.
- When a harness is stopped with a question open, the stream ends without a
  final update for its tool call.
- Shipping the adapter (bundle, download or bring your own) is undecided;
  today the user installs it, and the pin is exact.
- Claude only. opencode over ACP is a separate question (#940).

## Where the code is

- `crates/skein-proto/src/rooms.rs` (`FrontEnd`, `Harness.front_end`),
  `room_commands.rs` (`SetHarnessFrontEnd`), `structured.rs` and
  `request/structured.rs` (the wire types and requests, questions included),
  `harness_update/` (`HarnessUpdate`, #939) and `StructuredStreamItem`;
  `request/delivery.rs` (`sendPrompt` and `PromptImage`, #1170).
- `crates/skein-daemon/src/acp/` the ACP client: newline-delimited
  JSON-RPC over any `Read`/`Write`, no process, no harness knowledge.
  `connection.rs` can run a hook on the read thread when a reply is routed
  (the end of the replayed history).
- `crates/skein-daemon/src/structured/` the adapter (`adapter.rs`), its
  process, the session and its events, how a dead Claude Code is told
  (`agent_gone.rs`, `probe.rs`), the dialog store
  (`permissions.rs`), the question store (`questions.rs`), the form and answer
  mapping (`question_form.rs`) and the phase rule the two stores share
  (`dialog_phase.rs`); `trust.rs` (the folder trust check) and `brings/` (what
  a folder would bring, for the card);
  `translate.rs` (ACP update to `HarnessUpdate`) and
  `stream.rs` (`StructuredStream`: log, seq, subscribers).
  `harness_runner/structured_hooks.rs` feeds it from the session, holds the
  confirmed values and lays them over the adapter's updates.
- `crates/skein-daemon/src/harness_runner/structured.rs` and
  `structured_seam.rs` start, stop and restart; `harness_runner/started.rs` the
  `harness-started` event; `dispatch/structured.rs`
  the twelve requests; `harness_runner/structured_trust.rs` the folder trust
  report and accept; `dispatch/trusted_folders.rs` the list and removal;
  `db/folder_trust.rs` Skein's record;
  `dispatch/remote_scope/` the remote claim; `agent_api/mcp.rs` the refused
  trust names; `crates/skein-proto/src/folder_trust.rs` the report and list types;
  `harness_runner/structured_config.rs` `setConfigOption` and saving a confirmed
  pick (`remember_pick`); `harness_runner/structured_options.rs` the saved
  options (`reapply`, `overlay_update`, `note_confirmed`, `save_change`,
  `forget_dropped_options`); `structured/stream.rs` `session_started_overlaid`
  and `option_dropped`; `harness_phase/structured_permission.rs` the phase
  side; `prompt_delivery/structured_port.rs` the prompt port;
  `prompt_delivery/images.rs` the image checks; `user_echo` in
  `harness_runner/structured.rs` and `user_chunk` in `structured/translate.rs`
  drop image data from the stream;
  `room_store/commands.rs` the front-end command.
- App side: `app/src-tauri/src/commands/structured.rs` (the twelve commands),
  `socket_link/forward.rs` (the stream arm), `app/src/structured/`
  (`types.ts`, `api.ts`: `subscribeStructured` and the request wrappers;
  `StructuredView.tsx` and the files named in "The structured view";
  `transcript.ts` the reducer, `transcriptEntries.ts` its entry-list
  operations, `transcriptDialogs.ts` its permission and question rows,
  `skeinTags.ts` Skein's own tags; `QuestionDock.tsx`, `QuestionStep.tsx` and
  `questionDraft.ts` the question dock; `TrustCard.tsx`,
  `TrustBrings.tsx`, `trustCard.ts` and `trust.css` the trust card;
  `promptImages.ts`, `prepareImage.ts`, `useImagePaste.ts`, `ImageStrip.tsx`
  and `imageStrip.css` pasted images);
  `app/src/settings/pages/TrustedFoldersPage.tsx` (the Settings page);
  `app/src/useSetFrontEnd.ts` and
  `paletteItems.ts` the switch.
- Issues: #937 (this), #938 (the structured view and its stream), #939 (the normalized harness update type), #946 (history on resume), #963 (saved session options), #964 (a start that did not show), #974 (the start event), #1150 (a dead Claude Code), #1094 (the folder trust check), #1120 (the trust card), #1169 (questions), #1170 (pasted images). Recon:
  [structured-harness-recon.md](structured-harness-recon.md). The agent API
  side: [agent-api.md](agent-api.md).
