# skeind P4: approvals while unattended (#587)

Status: design, nothing built. D1 to D11 below were decided by the user on
2026-12-23. The rest is proposed and not put to the user (see "Proposed
decisions not put to the user"). Slices are not filed as issues yet.

Issue: #587. Epic: #575. Design: [skeind-design.md](skeind-design.md)
("Approvals while unattended"). P3:
[skeind-p3-design.md](skeind-p3-design.md) (remote mode). Events:
[skeind-event-sink.md](skeind-event-sink.md). Structured mode:
[structured-mode.md](structured-mode.md). Agent API:
[agent-api.md](agent-api.md). Remote mode user doc:
[remote-mode.md](remote-mode.md). Later consumers: the mobile client
(#589) and the A2A gateway (#941).

Wording changed 2026-12-31 (#1218): "host" meaning the computer whose
skeind a client reaches now reads "computer", because there is no
separate kind of host machine in
[skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
("one skeind per machine", not built). Where the content changed, a
"Changed" marker says so.

Since P3 the daemon runs on an always-on host and clients attach when
they like.

**Changed 2026-12-31 (one skeind per machine, O15):** read "always-on
host" as the skeind that holds the harness. It runs on any computer, a
laptop or desktop included, so it is no longer assumed to be always on.
A sleeping or switched-off computer sends no push, and after a reboot
skeind is back only with auto-start or when the app is opened (O10, O11;
not built). Reason: every computer runs one skeind.

A harness that reaches a permission prompt while nobody is
looking stops until somebody comes back to that terminal. P4 turns a
prompt into a record in the daemon, sends a push, and lets any client
answer it.

## Goals and non-goals

Goals:

- A permission prompt from a Claude harness, terminal or structured,
  becomes one approval record that any client can answer. The first
  answer wins.
- Prompts from opencode and Hermes become records and pushes too, marked
  as answerable only in the terminal.
- With no client attached, the user still hears about the prompt.
- A wait policy per room: keep waiting, deny after N minutes, or notify
  again.
- A notifier that fails or hangs never blocks or fails the hook.
- No path turns a lost or late signal into an allow.

Non-goals:

- Answering opencode or Hermes prompts from Skein (later, D1).
- "Always allow" from a client (D6).
- Allow or Deny buttons inside a push notification (D5).
- The mobile client (#589), APNs and FCM, the A2A gateway (#941).
- A sandbox. The approval record is not a security boundary against a
  hostile process on the daemon's account (see "Threat model").

## Decisions

D1 to D11 were each asked of the user and decided on 2026-12-23. The
standing decisions listed first come from earlier work; this doc relies
on them and does not reopen them:

- Several clients may attach to one daemon, and their phase inputs
  combine ([skeind-p3-design.md](skeind-p3-design.md) D15, lines
  375-399).
- A device token is a full login on the computer
  (`docs/skeind-p3-design.md:67-94`).
- Whether window focus mutes a notification is decided in each client
  (`docs/skeind-p3-design.md:1158-1160`).

### D1. Claude is answerable, the others are shown

Decided by the user, 2026-12-23.

**Decision.** In the first version, prompts from terminal Claude and
structured Claude are answerable from any client, through one approval
record type. opencode and Hermes prompts also create a record and a
push, marked not answerable ("answer in the terminal"). Answering
opencode is a later slice outside this phase.

**Reason.** Claude has a proven answer path for both front ends (the
experiment below for the terminal, the daemon's structured store for
structured mode). opencode has a reply API that Skein has never called,
and Hermes hooks are only observed today. A push is still useful for
both.

**Rejected.**
- opencode answerable now.
- Claude only.

**Consequences.**
- The record carries `answerable`.
- #587's open question about opencode is answered: shown now, answered
  later.

### D2. A bounded summary of the tool input, in memory only

Decided by the user, 2026-12-23.

**Decision.** The daemon reads `tool_input` and keeps a size-capped
summary in the pending record, in memory only. It goes to clients over
the authenticated socket. It is never written to disk, logs, the push,
the audit row or the agent API, and it is dropped when the record
resolves.

**Reason.** A remote answerer who sees only "Bash" is approving blind.

**Rejected.**
- The tool name only.
- Storing the full input.

**Consequences.**
- Privacy cost, stated plainly: a secret typed into a command line
  becomes visible on every attached client. Each of those clients already
  holds a full login on the computer.
- The hook route's comment that `tool_input` is deliberately never read
  (`crates/skein-daemon/src/agent_api/http/hooks.rs:25-27`) changes in
  the slice that adds the blocking route.

### D3. The push names the room and tool

Decided by the user, 2026-12-23.

**Decision.** The push has the title "Approval needed", a body with the
room name and tool name, and a link that opens that approval in a Skein
client. It never carries tool input. D9 adds the harness name to the
body.

**Reason.** A push service reads and caches message bodies. The user
needs enough to decide whether to get up.

**Rejected.**
- Ids only.
- Including the summary.

**Consequences.**
- Room and tool names (and, under D9, the harness name) leave the
  computer and reach the push service.
- This answers #587's open question about the push payload.

### D4. The push secret is an owner-only file

Decided by the user, 2026-12-23.

**Decision.** An owner-only file in the daemon data dir holds the topic
and the optional access token. It is created the way the TLS key is.
`settings.json` holds no secret, only non-secret notifier settings (kind,
server URL, enabled, link scheme). The secret is write-only: it is never returned to a client.

**Reason.** `settings.json` is plain strings that a client reads back
(`crates/skein-daemon/src/spawn_settings.rs:80-148`), and a computer
without the app has no reliable OS keychain.

**Rejected.**
- An environment variable.
- The OS keychain.

**Consequences.**
- On Windows the file uses `create_owner_only_file`
  (`crates/skein-pipe/src/win.rs:212`). On Unix it is created with
  `create_new` and mode 0600, as the TLS key is
  (`crates/skein-daemon/src/tls_identity/mod.rs:289-302`).

### D5. A push links, it does not answer

Decided by the user, 2026-12-23.

**Decision.** The push carries a link only. An answer always travels over
a client's own authenticated connection.

**Reason.** An action button would put a credential inside the message,
readable by the push server and by every subscriber of the topic.

**Rejected.**
- Allow and Deny buttons in the notification with a single-use token.

**Consequences.**
- Answering from a phone waits for a client that runs on a phone (#589).

### D6. A client answers with allow once or deny

Decided by the user, 2026-12-23.

**Decision.** For a terminal Claude approval, a client can allow once, or
deny with an optional short message. "Always allow" stays a choice made
only in the terminal.

**Reason.** A permanent rule widens what the agent may do from then on.
That is not a decision to take from a summary on another device.

**Rejected.**
- Offering Claude's suggested permanent rule to the client.

**Consequences.**
- `permission_suggestions` from the hook input is not read.
- Which options of a structured dialog a paired device may pick is D10.

### D7. Keep who answered, not what was asked

Decided by the user, 2026-12-23.

**Decision.** Each resolved approval writes one sqlite row with who
answered and no tool input.

**Reason.** The A2A design (#941) asked for a record of who approved
what.

**Rejected.**
- Keeping nothing.

**Consequences.**
- A new table, `approval_log` (see "Audit").

### D8. The hook waits 24 hours

Decided by the user, 2026-12-23.

**Decision.** The hook waits 24 hours for a remote answer (hook `timeout`
86400). Then it lets go and the dialog is answerable in the terminal only.

**Reason.** The prompt is most useful remotely when nobody is near the
terminal, which can last a night or longer than Claude Code's default
allows.

**Rejected.**
- 1 hour.
- Claude Code's default of 10 minutes.

**Consequences.**
- Not proven: no maximum is documented, and waits over 3 minutes are
  untested. Slice 3 checks it live.

### D9. The push body names the harness

Decided by the user, 2026-12-23.

**Decision.** The push body names the harness, as well as the room and the
tool.

**Reason.** Two harnesses in one room can then be told apart.

**Rejected.**
- Leaving it out.

**Consequences.**
- The harness name leaves the computer and reaches the push service.

### D10. A paired device picks once-kind options only

Decided by the user, 2026-12-23.

**Decision.** On a structured dialog, a paired remote device may pick only
once-kind options (allow once, reject once). Lasting options are offered
only to a client on the daemon's own machine.

**Reason.** A lasting option widens what the agent may do from then on, the
same concern as D6.

**Rejected.**
- Every option for a paired device.

**Consequences.**
- A `Remote` origin that picks a lasting option is refused `local_only`,
  through either answer request (see "Structured dialogs on the store").

### D11. Notifier settings change only on the daemon's machine

Decided by the user, 2026-12-23.

**Decision.** The notifier settings (server address, topic, token) can be
changed only by a client on the daemon's own machine: the desktop app for
its local daemon, the `skeind notifier` command on a computer without
the app (it also works where the app is installed). A paired device can
read the status only.

**Reason.** Whoever sets the topic chooses where notifications go.

**Rejected.**
- Paired devices too. A stolen token could redirect or switch off pushes.

**Consequences.**
- `notifier` `set` and `test` are refused `local_only` for a `Remote`
  origin.

## Today

**Terminal Claude.** The plugin's `PermissionRequest` hook is a command
hook marked `"async": true`, with no hook timeout. It runs curl with
`-m 3`, sends the hook JSON from stdin, discards the reply and always
exits 0
(`app/src-tauri/harness-config/claude-plugin/hooks/hooks.json:34-44`). It
reports a dialog. It cannot decide one.

The route (`crates/skein-daemon/src/agent_api/http/hooks.rs`):

- authenticates the room bearer token (lines 33-36);
- requires `X-Skein-Harness` to name a harness of the room (lines 41-47);
- reads `tool_name`, `agent_type`, `agent_id` and the session id (lines
  54-67);
- states that `tool_input` is deliberately never read (lines 25-27);
- hands a Hermes body to its own event (lines 50-53) and drops the ping
  for a structured record (lines 70-80);
- answers 204 on every path past authentication and the harness check
  (lines 52, 79, 108).

The token names one room
(`crates/skein-daemon/src/agent_api/auth.rs:10-16`). The harness header
is attribution on other routes; here it names what the event is about
(`hooks.rs:14-19`).

The hand-off to the phase machine applies the post-exit-shell gate
(`crates/skein-daemon/src/agent_api/phase_tap.rs:78-106`). The phase
machine stores the tool name, subagent type and subagent id
(`crates/skein-daemon/src/harness_phase/permission.rs:24-55`). It has one
`permission` slot per harness.

`permission` is cleared by:

- an end of turn, interrupt included (`translate/claude.rs:114-120`,
  `harness_phase/deferral.rs:55-77`), except that with delegated work
  outstanding it changes no phase (`deferral.rs:139-150`);
- the harness exiting (`harness_phase/lifecycle.rs:266-294`), and a stop
  or restart, where the runner drops the phase record or a new spawn
  replaces it (`harness_runner/mod.rs:629-647`,
  `lifecycle.rs:27-33`). A session switch (`/clear`, `/resume`) does not
  clear it (`lifecycle.rs:216-232`);
- a decisive keystroke
  (`crates/skein-daemon/src/harness_phase/io.rs:64-71`; "decisive" is
  Enter, Esc, Ctrl+C, a digit, y or n,
  `harness_phase/machine.rs:495-507`);
- a main tool result or a new prompt
  (`crates/skein-daemon/src/harness_phase/translate/claude.rs:103-113`);
- a subagent tool result, if the agent id matches or none was stored
  (`translate/claude.rs:175-181`, `permission.rs:108-125`);
- the transcript going away
  (`translate/claude.rs:128-131`, `permission.rs:76-81`).

There is no permission or approval table: the tables are listed in
`crates/skein-daemon/src/db/schema.rs` and a few sibling files, and none
is for prompts.

**Structured Claude.** The daemon already holds answerable dialogs in
memory, keyed per harness by the serialized ACP request id
(`crates/skein-daemon/src/structured/permissions.rs:119-146`). `answer`
(lines 172-227) keeps the dialog pending if the send fails, `remove`
(lines 229-254) settles the phase, and `session_ended` (lines 385-403)
drops all of a harness's dialogs. There is no timeout. The wire type
`PendingDialog` has the tool name, title, options and subagent id and
type, and no tool input
(`crates/skein-proto/src/structured.rs:66-85`); the answer is `selected`
or `cancelled` (lines 94-99). The requests are in
`crates/skein-proto/src/request/structured.rs:15-40` and dispatched in
`crates/skein-daemon/src/dispatch/structured.rs:61-83`. A second answer
finds no dialog and is refused `unknown_request`
(`permissions.rs:185-189`, `:209-213`). The remote scope claims nothing
for any structured request
(`crates/skein-daemon/src/dispatch/remote_scope/claims.rs:136-137`). The
phase entry points are in
`crates/skein-daemon/src/harness_phase/structured_permission.rs:30-66`.

**opencode.** Only ids are parsed from the permission events: v1 in
`crates/skein-daemon/src/harness_events_opencode/frames.rs:249-276`, v2
in `crates/skein-harness/src/opencode/v2.rs:186-193`, mapped in
`harness_events_opencode/v2/translate.rs:124-137` and applied in
`crates/skein-daemon/src/harness_phase/translate/opencode.rs:141-157`.
Nothing sends a reply. The daemon's opencode POST is session creation
(`crates/skein-daemon/src/opencode_sidecar/http/mod.rs:89-95`).

**Hermes.** `pre_approval_request` and `post_approval_response` are
observed (`crates/skein-harness/src/hermes/hooks.rs:61-62`, fields at
92-97, parsed at 131-133; `docs/hermes-recon.md:219-222`;
`docs/agent-api.md:1397-1430`). The routes answer 204. Hermes sends a
first `pre_approval_request` with surface `smart` that shows no dialog
(`docs/agent-api.md:1426-1430`).

**Trust.** A request's origin is `Local` (the owner-only socket) or
`Remote { device_id }`
(`crates/skein-daemon/src/dispatch/context.rs:8-14`). The client kind
(app, tray, cli) arrives in the hello
(`crates/skein-proto/src/wire/hello.rs:8-31`) and is kept per connection
(`crates/skein-daemon/src/transport/connection.rs:385-388`), but is not
part of the request context (`context.rs:18-23`). A device token is a
full login (`docs/skeind-p3-design.md:71-75`). The network port serves no
agent API (`docs/skeind-p3-design.md:700-702`). `PROTO_VERSION` is 16
(`crates/skein-proto/src/lib.rs:51`). `resolve` and the approve and
sign-off names are refused by name
(`crates/skein-daemon/src/agent_api/mcp.rs:83-107`, applied at 268).

**Push.** The daemon has no notifier, and the settings struct holds no
secret field (`spawn_settings.rs:80-148`). `skeind-design.md` only
proposes one (`docs/skeind-design.md:239-249`).

**Links.** skeind passes `None` as the link scheme
(`crates/skeind/src/run.rs:90-97`) to `Daemon::build`
(`crates/skein-daemon/src/daemon.rs:451-458`), so a push link cannot
exist today and the shipped daemon's agent API returns no room links
either (`agent_api/links.rs:45-51`). The app builds skeind's argv without
a scheme (`app/src-tauri/src/daemon_proc.rs:196-208`), though it has one
(lines 163-165).

## The experiment

Claude Code 2.1.357 on Windows 11, the interactive TUI driven through a
pseudo-terminal in a scratch folder, `--permission-mode default`, a
throwaway hook passed with `--settings`, one Bash call per run. Below,
"experiment" means this.

| Case | Result |
| --- | --- |
| `-p` mode, hook allows or denies | The hook decides, both ways |
| Interactive, hook still waiting | The dialog is visible while the hook waits |
| Hook allows while the dialog shows | The dialog closes and the tool runs with no keystroke (about 30 ms from hook answer to dialog closed) |
| Hook denies while the dialog shows | The dialog closes, Claude shows the hook's message and continues its turn |
| Terminal Allow first | The tool runs at once. The hook process is left running and gets no signal. A late hook answer is accepted and ignored |
| Terminal Esc or "No" | The hook process is killed within about 1.5 s. A late answer is ignored |
| Hook timeout (10 s configured) | The hook is killed at the timeout. The dialog stays and is answerable. Nothing is shown on screen |
| Hook exits 1 with no output, or exits 0 with empty stdout | The dialog stays and is answerable |
| Claude quits while the hook waits | The hook is gone within 5 s |
| `http` hook type | Same behaviour: an answer closes the dialog, a terminal allow leaves the request open, Esc closes the connection in 0.36 s, a timeout closes it, a server hang-up leaves the dialog answerable |

Not run: skeind going away while the real curl hook waits. The expected
behaviour (connection reset, curl fails, the command still exits 0 with
empty output, the dialog stays) is derived from the rows "exits 0 with
empty stdout" and "server hang-up" above. Slice 3's live check covers it.

The hook input had these fields: `context_window`, `cwd`, `effort`,
`hook_event_name`, `model`, `permission_mode`, `permission_suggestions`,
`prompt_id`, `scratchpad_dir`, `session_id`, `tool_input`, `tool_name`,
`transcript_path`. There is no per-request id and no `tool_use_id`. A
Bash `tool_input` has `command` and `description`.

Not covered: subagent dialogs (so `agent_id` was not seen), several
dialogs at once, tools other than Bash, macOS and Linux, waits longer
than 180 s, and Skein's real plugin hook.

What the documentation says
(<https://code.claude.com/docs/en/hooks>, read 2026-12-23):

- the output is
  `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`,
  with `"deny"` and an optional `message` for a denial;
- `timeout` is in seconds, default 600, with no documented maximum;
- async hooks cannot decide;
- on timeout or failure the normal permission flow continues, unless
  `onFailure: "block"` is set;
- `http` hooks interpolate environment variables in `headers` only, not
  in `url`.

Upstream reports that we have not verified: for background subagents the
dialog is held back until the hook returns
(<https://github.com/anthropics/claude-code/issues/82150>); a contributor
comment says the UI shows while the hook runs
(<https://github.com/anthropics/claude-code/issues/12176>); there is no
resolution event after a terminal allow
(<https://github.com/anthropics/claude-code/issues/116226>).

### opencode, from source reading

Read at <https://github.com/anomalyco/opencode>, tags v1.18.35 and
v2.6.7. Nothing was run.

- v1: `POST /permission/{requestID}/reply` with
  `{reply: once|always|reject}`.
- v2: `POST /api/session/{sessionID}/permission/{requestID}/reply` with
  `{decision}` (the field was `reply` in 2.0.0 to 2.0.3), basic auth.
- A second reply gets not-found. Endpoints list pending requests.
- `reject` also rejects the other pending requests of the session.
- The asked event carries `permission` and `patterns` (v1) or `action`
  and `resources` (v2), and no title.

### ntfy, from its documentation

<https://docs.ntfy.sh>, server 2.39.0.

- Publishing is one POST. JSON to the server root takes `topic`, `title`,
  `message`, `click`, `priority` and `sequence_id`.
- No end-to-end encryption. Bodies are cached 12 h by default.
- On ntfy.sh the topic name is the only secret, and whoever can read a
  topic can also publish to it. A bearer token is optional.
- Updating or clearing a message by sequence id works on Android and the
  web, not on iOS.
- An `http` action button would carry a credential in the message.
- A self-hosted server delivering to iOS forwards only a hash and a
  message id upstream.

## Target

Three kinds of source feed one in-memory approvals store in skeind: the
Claude hook, the structured session's ACP request, and the observed
opencode and Hermes events. The store publishes changes on the event
stream, hands pushes to the notifier, takes answers from clients and
writes the audit row. Figure 1 shows a terminal Claude approval, with the remote answer and the
"terminal answered first" branch.

```mermaid
sequenceDiagram
	autonumber
	participant CC as Claude Code
	participant H as Hook curl
	participant R as skeind route
	participant S as Approvals store
	participant N as Notifier
	participant A as Client A
	participant B as Client B
	CC->>H: hook JSON on stdin
	H->>R: POST approval, stays open
	R->>S: open record
	S-->>A: opened
	S-->>B: opened
	S->>N: push if still pending
	alt answered from a client
		A->>S: answer allow
		B->>S: answer deny
		S-->>B: already_answered
		S->>R: decision
		R-->>H: 200 decision JSON
		H-->>CC: stdout, exit 0
		S-->>A: resolved via client
		S->>N: withdraw
	else answered in the terminal first
		CC->>CC: user allows in the dialog
		S->>S: correlated tool result
		S->>R: release, no decision
		R-->>H: 204
		H-->>CC: no output, exit 0
		S-->>A: resolved via terminal
		S->>N: withdraw
	end
```

Figure 1. Renders "The blocking hook", "Release rules" and "The
notifier"; non-normative, the text is authoritative.

1. Claude Code starts the hook. Its own dialog is on screen too.
2. The curl posts to the new route and waits.
3. The route opens a record. The store mints the approval id.
4. Client A receives the change event.
5. Client B receives the change event.
6. The store hands the push to the notifier, which sends it only if the
   record is still pending after the delay.
7. Client A answers allow.
8. Client B answers deny a moment later.
9. B is told `already_answered`.
10. The store gives the decision to the waiting route.
11. The route answers 200 with the hook decision JSON.
12. The hook prints it and exits 0. Claude closes its dialog.
13. A sees the record resolved.
14. The notifier withdraws the push, where the platform can.
15. Other branch: the user allows in Claude's own dialog. The hook gets
    no signal.
16. Skein notices from the correlated tool result.
17. The store releases the waiting route with no decision.
18. The route answers 204.
19. The hook exits 0 with no output.
20. Clients see the record resolved by the terminal.
21. The notifier withdraws the push, if one was sent.

Figure 2 shows the life of one record.

```mermaid
stateDiagram-v2
	state "pending" as P
	state "pending-detached" as D
	state "resolving (not on the wire)" as G
	state "resolved" as X
	[*] --> P: request arrives
	P --> G: client answer or policy
	G --> X: via client or policy
	G --> X: hook lost while sending, applied unknown
	G --> P: backend send failed
	G --> X: via withdrawn
	G --> X: via terminal
	P --> X: via terminal
	P --> X: via withdrawn
	P --> D: hook connection closed
	D --> X: via terminal
	D --> X: via withdrawn
	X --> [*]: tombstone expires
```

Figure 2. Renders "The approval record" and "Release rules";
non-normative, the text is authoritative. When the hook connection is lost
while an answer is being sent, the record resolves with that verdict and
`applied: unknown`.

## The approval record

### Identity

The daemon mints `apr_` followed by 128 random bits in hex when a request
arrives, because the hook input has no per-request id (experiment). It
appears in push links, so it must be unguessable. It is an address and
never a credential: knowing it grants nothing.

### The store

A new daemon module, `crates/skein-daemon/src/approvals/`, holds the
records in memory behind one lock.

- Pending records are never persisted. A PTY and a structured adapter die
  with skeind, so nothing pending can outlive it.
- Resolved records stay as tombstones (the newest 256, for 10 minutes),
  so a late answer gets `already_answered` and not `unknown_approval`.
  The count cap evicts whether or not `applied` is set. The 10-minute age
  limit starts when `applied` is set (see "Did the answer apply?"), or at
  resolve for a record that no client or policy answered.
- Answering is a compare-and-set under the store lock, `pending` to
  `resolving`, before any backend call (see "While resolving").

### While resolving

Signals that arrive while a record is `resolving` are queued and applied
when the backend call returns.

- **claudeHook.** If the hook connection is already gone, the record is
  `detached` and the answer is refused `not_answerable` before the
  compare-and-set. If the connection dies while the answer is being
  written, the record resolves with the verdict and `applied: unknown` at
  once. A later tool result does not change it, because a terminal answer
  would otherwise be credited to the client.
- **acp.** `NotPending` from the adapter resolves the record
  `via: withdrawn` and the caller gets `already_answered`. A failed send
  (`send_failed`) returns the record to `pending`, as a structured dialog
  does today (`permissions.rs:172-176`), unless the session ended
  meanwhile; then it resolves `via: withdrawn`.

### Fields

The wire type `Approval` lives in a new
`crates/skein-proto/src/approvals.rs`.

| Field | Meaning |
| --- | --- |
| `id` | `apr_` + 32 hex characters |
| `roomId`, `harnessId` | Where the prompt is |
| `kind` | The harness kind |
| `source` | `claudeHook`, `acp`, `opencode` or `hermes` |
| `answerable` | Whether a client can answer it |
| `detached` | The waiting hook is gone |
| `toolName` | What is being asked, without input |
| `terminalTouched` | A decisive key was typed in that PTY |
| `applied?` | `yes`, `no` or `unknown`, after a client or policy answer |
| `agentId?`, `agentType?` | The subagent that asked |
| `options` | `acp`: the adapter's options. `claudeHook`: allow and deny. In the event, only `optionId` and `kind` |
| `openedAtMs` | When it opened |
| `state` | `pending`, or `resolved` with the fields below |
| `notifyCount` | Pushes sent for it |

A resolved state carries `outcome` (`allowed`, `denied`, `cancelled`,
`none`), `via` (`client`, `terminal`, `policy`, `withdrawn`), `by`
(`local{clientKind}`, `device{deviceId}` or `none`) and `atMs`. A
terminal answer has outcome `allowed` or `denied` when its correlated
tool result says so, else `none`.

A hook record also keeps, in memory and never on the wire, its tool name,
a SHA-256 of the canonical `tool_input` (sorted object keys) and, once
found, its `tool_use_id`.

The client kind in `local{clientKind}` comes from the request context,
which does not carry it today (`context.rs:18-23`); slice 1 adds it. The
`Answerer` itself is built from `ConnectionOrigin` (see "Who may
answer").

### The summary

The summary `{text, truncated}` is not a field of the event. Only
`approvals.list` and `approvals.get` return it. Option names can carry tool input too (an
adapter option can read "Always allow `<command pattern>`"; the names come
from the ACP request,
`crates/skein-daemon/src/structured/events.rs:177-181`). So in the event
form of the record, `options` carry only `optionId` and `kind`, and an
option's `name` is returned only by `approvals.list` and `approvals.get`.
The tray, which also subscribes to events, and the daemon's replay log
therefore never hold tool input.

An ACP tool call title is tool input, since it can be the command itself
(`crates/skein-daemon/src/structured/events.rs:170-183`). So the record
has no `title` field; an `acp` record's summary is the dialog title,
capped like every summary. No raw input is carried today
(`events.rs:14-25`, `crates/skein-daemon/src/acp/wire.rs:27-38`); slice 2
checks whether the pinned adapter sends `rawInput` and uses it if so.
One gap stays, unchanged: the `structured` stream's `permission_request`
update already carries the title and the option names to attached views
(`structured/permissions.rs:319-353`).

| Tool | Summary |
| --- | --- |
| Bash, PowerShell | The command |
| Edit, Write, Read, NotebookEdit | The file path |
| WebFetch | The url |
| Anything else | The input as compact JSON |

It is capped at 2,000 characters with a `truncated` flag. A truncated
command can hide its end, so the client shows that it was cut. The tool
name is capped in length and restricted to printable characters, because
it reaches the push.

## Requests and the event

A new request group, `approvals`:

| Request | Reply |
| --- | --- |
| `list` | Pending records with summaries and option names, and the event seq they are valid at |
| `get {id}` | One record, with summary and option names |
| `answer {id, verdict?: allow\|deny, optionId?, message?}` | Nothing, or a refusal |

`list` uses the watermark pattern of the rooms load, where the reply
carries the seq it is valid at
(`crates/skein-daemon/src/db/rooms.rs:35-39`) and the client drops events
at or below it.

Refusals: `unknown_approval`, `already_answered`, `not_answerable`
(observed sources, detached records and the two tools under "Shape"),
`invalid_option`, `send_failed`, `local_only` (a `Remote` origin picking a
lasting option, D10) and `person_only` (see "Who may answer").

The parameters depend on the source, and no ambiguous combination is
accepted, so there is no precedence rule:

- `claudeHook`: `verdict` is required and `optionId` is refused.
  `message` goes only with `deny`, capped at 500 characters.
- `acp`: `optionId` is required, and a `verdict` that is present must
  match the option's kind. An ACP answer has nowhere to carry a message
  (`crates/skein-proto/src/structured.rs:94-99`), so `message` is refused.

Every such mismatch is refused `invalid_option`.

The event `skein://approval-changed` goes on the sequenced stream
([skeind-event-sink.md](skeind-event-sink.md)) with the change (`opened`,
`changed`, `resolved`) and the record without its summary and without
option names.

## Structured dialogs on the store

`StructuredPermissions` tells the approvals store when a dialog is
requested and when it is removed. The existing `structured` `permissions`
and `permissionAnswer` requests keep working. Both entry points go
through the same compare-and-set, so there is one winner. The structured
pair is marked deprecated for a later removal.

A `Remote` origin may choose only a once-kind option (allow once, reject
once) of an ACP dialog (D10). A local client keeps every option. The limit
applies on both entry points, so it cannot be avoided by using the older
request. Both `approvals.answer` and `permissionAnswer` refuse a lasting
option from a `Remote` origin with `local_only`; the older request
otherwise keeps its own refusal codes (`unknown_request`).

## The blocking hook

### Shape

The hook stays a `command` hook with curl. An `http` hook cannot take the
daemon's ephemeral port in its URL, since variables are interpolated in
headers only.

- A new route, `POST /api/harness/approval`, holds the request open. The
  old `/api/harness/permission` stays for Hermes.
- `"async"` is removed. The hook `timeout` is 86400 (D8) and curl's
  `--max-time` matches it, with a short connect timeout.
- The curl no longer discards the body (`-o /dev/null` goes), because
  stdout is the decision. `-f` stays, so an HTTP error prints nothing.
- `exit 0` stays. `onFailure` is never set.
- The route answers 200 with the decision JSON when a client or the
  policy answered. It answers 204 with no body when the record resolved
  any other way, which is "no decision": Claude's own dialog rules.
- The room bearer token can open a request. It can never answer one.
- The route sits with the other hook routes behind `hook_auth_gate` with
  their raised body limit (`agent_api/http.rs:152-170`), because a Write
  input can exceed the 1 MiB of the rest of the API.

The route answers 204 at once, with no record, when:

- `approvals.enabled` in `settings.json` is off (default on). The phase
  is still fed, so this is today's behaviour;
- the record is structured, whose signal is the ACP request
  (`hooks.rs:68-80`);
- the post-exit-shell gate rejects the ping
  (`phase_tap.rs:43-57`);
- a cap is reached: at most 30 approval requests per room per minute and
  16 pending records per harness. The terminal dialog still works, the
  phase is still set as today, and there is no record and no push.

`AskUserQuestion` and `ExitPlanMode` get a record that is not answerable,
and the route answers 204 at once: the hooks documentation says an allow
for these needs `updatedInput`, and `ExitPlanMode` changes the permission
mode. Such a record resolves by signals 1 and 3 below.

A wholesale settings save must preserve the `approvals` block, as it does
`structuredAdapterPath` (`spawn_settings.rs:142-147`).

### Release rules

A hook record is released only by its own signals. With two dialogs, one
tool's result, or a parallel auto-approved `Read`, must not release the
other.

**Correlation.** The hook input has no `tool_use_id` (experiment) but has
`tool_name` and `tool_input`, and the transcript's assistant `tool_use`
row has `id`, `name` and `input`
(`crates/skein-daemon/src/harness_actions_claude.rs:184-216`). The record
takes the newest unresolved `tool_use` row with the same name and input
hash that no other record holds, from the main transcript when it has no
agent id, else from that subagent's transcript. It tries when it opens
and again on each new row. The adapter reads both kinds of file row by row
(`harness_events_claude/tick.rs:311-333`,
`harness_events_claude/subagents.rs:278-304`), but its events carry no
`tool_use_id` today (`harness_events_claude/parse.rs:278-279`,
`subagents.rs:372-376`), so slice 3 adds them. Whether the `tool_use` row
is on disk before the hook fires, and whether its `input` matches the
hook's `tool_input`, are **unverified**; slice 3 checks both. A record
that cannot be correlated stays `uncorrelated`.

**A client or policy answer** returns the decision. The phase is cleared
with the stored agent id through the existing `clear_permission`. A
client's answer releases no other record.

**Signals,** and what each does to hook records:

1. **A `tool_result` for the correlated `tool_use_id`.** A pending record
   resolves `via: terminal`: `allowed` when the result is not an error,
   `denied` when it is a denial, `none` for any other error (a tool that
   ran and failed also sets `is_error`). This is the only way a terminal
   Allow is noticed, since it gives the hook no signal (experiment). For a
   record already answered, the result sets `applied` if it has no value
   yet.
2. **The hook connection closes with no answer sent** (hook timeout,
   terminal Esc or No, Claude exit). The record becomes `detached`, is no
   longer answerable, and resolves by signal 1 or 3.
3. **End of turn of the main session**, interrupt included. Every pending
   record of that harness with no agent id resolves `via: withdrawn`. The
   store takes the adapter's `AwaitingPrompt` event
   (`translate/claude.rs:114-120`), not the phase change: today
   `set_waiting_from_adapter` always leaves `permission`
   (`harness_phase/deferral.rs:55-77`), but it is not reached while
   delegated work is outstanding (`deferral.rs:139-150`). A subagent's
   exit does the same for that agent id's records. Harness exit, restart,
   session switch, room archive, `approvals.enabled` turned off and skeind
   stop resolve every record of the harness `via: withdrawn`.
4. **A decisive keystroke in that PTY** (`harness_phase/io.rs:64-71`)
   releases nothing. It sets `terminalTouched` on the harness's pending
   hook records: someone is at the terminal, so no push, re-notify or
   auto-deny is sent for a touched record. The client shows it as "may
   have been answered in the terminal", and it stays answerable.
5. **An unrelated tool result, a task-notification prompt row or PTY
   output:** nothing.

An uncorrelated record can be detached by signal 2 and resolves only by
signal 3. A resolution by any signal ends a waiting hook with a 204.

**Did the answer apply?** A terminal Allow by mouse leaves the record
pending until the tool finishes, so a client Deny can win the
compare-and-set while the tool is running. After a client or policy
answer, `applied` records what happened: `yes` when the correlated result
agrees with the verdict (allow, and a result that is not a denial; deny,
and the hook-denial error result), `no` when it contradicts it, `unknown`
when the record is uncorrelated or nothing has confirmed it in time. The
client shows "answered, not yet confirmed" until it is set. The shape of
the denial result is unverified; slice 3 records it.

`applied` always gets a value. Every event that ends a harness's turn or
its process sets `applied: unknown` on that harness's answered records
that have none: end of turn (`AwaitingPrompt`, for records with no agent
id only, so a subagent still running keeps its own), a subagent's exit
(for that agent's records), harness exit, restart, session switch, room
archive, `approvals.enabled` turned off and a clean skeind stop. After a
skeind crash, audit rows with no `applied` are set to `unknown` at the
next start. Once set, the value does not change. Setting it emits
`approval-changed` (kind `changed`).

Invariant: the only path to a 200 with `allow` is a person's answer that
won the compare-and-set. No lost, late or duplicated signal can produce
an allow, and neither can a timeout, disconnect, restart or policy.

The phase machine keeps its single `permission` slot and its clearing
rules. The store applies a signal to the records first. If the phase then
leaves `permission` while the harness has hook records still pending,
untouched and attached, the store opens `permission` again with the oldest,
as the structured store does (`permissions.rs:248-251`).

### skeind restart

Nothing pending survives, and Claude dies with its PTY. A clean shutdown
resolves pending records first, so that no held request delays the stop,
and writes `withdrawn` audit rows on a best-effort basis.

### Subagents

`agent_id` and `agent_type` from the hook payload are stored on the record
and keep driving the existing subagent correlation
(`permission.rs:108-125`) unchanged.

Upstream reports that a background subagent's dialog is held back while a
hook runs (issue 82150). If that is so, a user at the desk sees no
terminal dialog while the hook waits. The desktop client must therefore
show and answer approvals itself (slice 8), and slice 3 includes a live
check of a subagent dialog.

## Observed sources

opencode and Hermes records have `answerable: false`.

- **opencode.** The parsers in `harness_events_opencode` and
  `skein-harness` also keep `permission` and `patterns` (v1) or `action`
  and `resources` (v2). The tool name is the permission or action, and
  the patterns or resources are the summary, under D2's rules.
  `permission.replied` resolves the record `via: terminal`.
- **Hermes.** A record opens on the `cli` or `gateway`
  `pre_approval_request`, never on `smart`. `post_approval_response`
  resolves it `via: terminal`, with the outcome from `choice`. The
  summary is the hook's `description`, already capped at 500 characters
  (`docs/agent-api.md:1416-1417`).

## Timeout policy

`Room.approvalPolicy` is `{mode: wait | autoDeny | renotify, minutes}`.
It is optional with a serde default, as every new `Room` field must be
(`crates/skein-proto/src/rooms.rs:205-210`), and written through
`PatchRoom` (`crates/skein-proto/src/room_commands.rs:167-171`). A room
without one uses `approvals.defaultPolicy` from `settings.json`, which
defaults to `wait`.

A deadline worker, `skein-approvals`, modelled on the phase deadline
driver (`crates/skein-daemon/src/harness_phase/driver.rs:1-20`), applies
it with an injected clock.

| Mode | What happens |
| --- | --- |
| `wait` | Nothing. The record stays until something resolves it |
| `autoDeny` | After N minutes an answerable, untouched record resolves `via: policy`: a hook deny with a message, or the reject-once option of an `acp` record. Any other record stays pending |
| `renotify` | A push every N minutes after the first push, at most 5 times, untouched records only |

The policy has its own store entry point, which takes no verdict and can
only deny.

## Audit

A table `approval_log`: id, room id, harness id, harness kind, source,
tool name, agent id and type, outcome, via, answerer kind, device id,
`applied`, opened, resolved. One row is written per resolved record, and
`applied` is updated once if it was not yet known (see "Did the answer
apply?"; after a crash, the next start sets the missing ones to
`unknown`). It is pruned to the newest 2,000 rows. It holds no
summary and no deny message.

## The notifier

### Interface

A trait `Notifier` with `name`, `capabilities {withdraw}`,
`notify(Notification) -> handle` and `withdraw(handle)`.
`Notification` is `{approvalId, title, body, link?}`.

- A worker thread, `skein-notifier`, owns a ring buffer: a mutex-guarded
  deque of 64. A push onto a full deque drops the oldest and logs a
  warning. Withdraws use the same queue.
- Each HTTP call has a 10 s timeout, with 3 tries and backoff. A retry is
  rescheduled and never blocks later items.
- The hook path never waits for any of it.

### When a push is sent

A push is sent when a record is still pending, and untouched, 20 s after
it opened, so an answer at the desk sends none. It is sent at once when no
app client is connected (the tray and the CLI do not count). Known limit:
any connected app client counts as possibly attended, so an idle desktop
only delays the push by 20 s. Re-notify intervals count from the first
push. The body of a detached or not-answerable record says to answer in
the terminal. On resolve the notifier withdraws the push, best effort:
this works on Android and the web, not iOS. A stale push is harmless,
because the daemon refuses a stale answer itself.

### ntfy

One JSON POST to the server root, with `sequence_id` set to the approval
id and `click` set to the link.

The link uses the build's deep-link scheme, in the shape room links have
today (`crates/skein-daemon/src/agent_api/links.rs:27-43`), with one more
parameter:
`<scheme>://room/<id>?daemon=<daemonId>&harness=<id>&approval=<aprId>`.
The app parses room links in
`app/src-tauri/src/open_request/link.rs:64-71`, which slice 8 extends with
`approval`.

skeind has no scheme today (see "Today"), so it gets one in two ways:

- a new optional argument `--link-scheme <scheme>`
  (`crates/skeind/src/args.rs:118-144`) that the app's launcher passes
  when its build has one (`app/src-tauri/src/daemon_proc.rs:196-208`). It
  is also what gives the agent API its room links;
- for a headless host, the notifier setting `linkScheme`, default `skein`
  (the release scheme).

The argument wins over the setting.

**Changed 2026-12-31 (one skeind per machine, O3):** once built, skeind
knows its link scheme from its build, with or without the app. The app
then does not need to pass `--link-scheme`, and the `linkScheme` setting,
which was only for the headless package, is not needed. Until that
lands, the two ways above apply. Reason: the start command carries no
behaviour.

### Settings and the secret

`settings.json` holds `notifier {kind, serverUrl, enabled, linkScheme}`,
none of them secret (`kind` and `linkScheme` are proposals, q). A
whole-settings save must preserve the `notifier` block, as it does the
`approvals` block. The topic and token are in `<data_dir>/notifier/ntfy.secret` (D4).
`notifier set` rotates it by writing a new owner-only temp file and
renaming it over the old one.

A request group `notifier`:

| Request | Does |
| --- | --- |
| `status` | `hasTopic` and `hasToken` booleans, last success, last error. Never the values |
| `set` | Writes the settings and the secret |
| `test` | Sends a test push |

`set` and `test` are refused `local_only` for a `Remote` origin, as
`openPairing` is
(`crates/skein-daemon/src/dispatch/devices.rs:27`). A computer without
the app is configured with a new `skeind notifier set|test|status`
command over the local socket; it works where the app is installed too.
An error text stored for `status` must not include the topic or the
token.

## Who may answer

Any client on the local socket, and any paired device (`Remote` origin).

Never:

- the agent API. There is no verb. `answer_approval`, `allow` and `deny`
  join the names refused by name beside `approve` and `sign_off`
  (`agent_api/mcp.rs:95-107`);
- the hook routes;
- an A2A peer;
- the daemon-to-daemon peer credential that a sibling effort is designing
  in `docs/skeind-p3b-design.md` (not present on this branch). The
  boundary is: a peer credential never answers an approval.

The check lives in the store. Its answer function takes an `Answerer`
value that can only be built from a `ConnectionOrigin`
(`dispatch/context.rs:8-14`) by one exhaustive `match`, so a new origin
variant fails to compile until someone decides. `approvals.answer` and the
old `structured` `permissionAnswer` both go through it. The refusal code
is `person_only`.

This sets a requirement on other designs: a daemon-to-daemon peer or an
A2A gateway must connect under its own origin variant, never as
`Remote{device_id}` or over the local socket as a client. A peer
credential never answers an approval. Whether an A2A peer may ever answer
is #941's question; this design's answer is no.

## Wire and remote scope

The new request groups and event bump `PROTO_VERSION`: 16 to 17 in the
slice that adds `approvals`, and again in the slice that adds `notifier`
if it ships in a later release. `Room.approvalPolicy` changes the room
wire form and follows the same rule. Each bump comes with golden tests,
and the release notes must say that paired hosts need `skeind update`
(`docs/remote-mode.md:314-320`).

**Changed 2026-12-31 (one skeind per machine, O6):** once built, paired
computers still need the same version. A computer with the app gets it by
the app's update, one without the app by `skeind update`. Reason: where
the app is installed, its bundled skeind is the one that runs.

For a `Remote` origin, `approvals.*` claims the folder of the record's
room. The claims table works from the request alone
(`remote_scope/claims.rs:95`), and `get` and `answer` name only an
approval id, so they need a claim kind that looks the record's room up in
the store. `list` returns only records of rooms in scope. `notifier.*`
claims nothing and checks its own origin.

## Threat model

**Assets.** The decision to let a tool run. Secrets inside tool input.
The push topic and token. Device tokens.

**Trust boundaries.** The daemon's local socket and network port. The
loopback agent API that harnesses reach. The push service, which is
outside the user's control unless self-hosted.

| Actor | What they can try | What stops it | Residual risk |
| --- | --- | --- | --- |
| An agent in a harness (holds the room bearer token and loopback access) | Open fake requests: push spam, misleading tool names | A per-room rate cap, length and character limits, and no answer verb anywhere in the agent API | It runs as the same OS user as skeind, so it can connect to the owner-only local socket like any local process and answer as `Local`. P3 calls the same access "today's accepted local risk" (`docs/skeind-p3-design.md:1342`). The approval gate is not a sandbox against a hostile process on the same account; Claude Code's own permission rules remain the enforcement |
| The push server operator, or a topic reader | Read messages | No tool input in the push; no credential in the message | Learns room, harness and tool names and approval ids. Cannot answer |
| A topic publisher (an ntfy.sh topic is write-open to anyone who knows its name) | Send spoofed notifications with a link | The client opens only its own scheme; an unknown approval id shows a notice and does nothing | A misleading notification on the phone, possibly with a link to another site |
| A stolen device token | Answer approvals | It is already a full login (p3 D1); revoke closes it; the audit row names the device | Answers until revoked |
| A second client racing | Answer the same record | Compare-and-set; the loser gets `already_answered` | None |
| A client answering a prompt already answered in the terminal | A stale verdict | It is recorded honestly (`applied: no` or `unknown`); it cannot change what Claude did | The audit shows a verdict that had no effect |
| An agent that opens many prompts | Exhaust its own room's cap so its real prompts get no record | The caps are per room and per harness, and the phase badge and local notifications still fire | No record or push for that room's prompts until the cap frees |
| A process running as the same OS user, a harness included | Read the push secret file | Owner-only file; the same boundary as the local socket | It can read the topic and token |
| A compromised remote daemon, against the desktop client | Show false approvals | A client keys approvals by daemon id and sends the answer only to that daemon | False approvals for its own rooms only |
| A peer daemon or A2A caller | Answer an approval | Refused by origin, `person_only` | None while the match stays exhaustive |
| Anyone who sees a client or a log | Read secrets in tool input | Summary cap, memory only; summary and option names not in events, logs, audit or push | Visible on every attached client while pending (D2) |
| A slow or failed push server | Block the harness | A bounded queue and timeouts on a separate thread; the hook never waits | A missed push |
| A wedged or killed hook | Leave a record that allows later | The release rules; no path to allow without a person | A detached record until its tool result or the turn ends |

## Proposed decisions not put to the user

Each is described above; the reason is given here.

- **a. Identity.** `apr_` + 128 random bits, because the hook input has
  no request id and the id appears in links.
- **b. Store.** Memory only, with tombstones, because nothing pending can
  outlive skeind and a late answer deserves a true reason.
- **c. Record fields.** One type for all four sources, with the summary
  outside the event so the tray and replay log never hold tool input.
- **d. Summary rules.** The one field per tool that says what will
  happen, capped, because the client cannot show an unbounded input.
- **e. Requests.** `list`, `get`, `answer` and one event, matching how
  the rooms load and its stream already work.
- **f. Structured path.** Both entry points share one compare-and-set,
  because two stores would allow two winners.
- **g. Hook mechanics.** A blocking command hook on a new route, because
  an `http` hook cannot reach an ephemeral port.
- **h. Release rules.** Each record is released by its own correlated
  tool result or the end of its turn, because a terminal Allow tells the
  hook nothing and a harness can have several dialogs.
- **i. Restart.** Nothing pending is restored, because the process that
  asked is gone.
- **j. Subagents.** Keep the existing correlation, and require the client
  UI because of the upstream report.
- **k. `approvals.enabled`.** A switch back to today's behaviour, because
  the hook contract is upstream's and can change.
- **l. Timeout policy.** Per room with a daemon default, `wait` unless
  set, because #587 asks for it and `skeind-design.md` names the default.
- **m. Audit.** 2,000 rows without input, which bounds the table and
  keeps D7.
- **n. Notifier.** A trait and a worker with a 20 s delay, so another
  service can be added and an answer at the desk stays quiet.
- **o. Who may answer.** People's clients only, because an agent that can
  answer its own prompt removes the gate.
- **p. Wire.** Version bumps with golden tests, the existing rule.
- **q. Notifier settings fields.** `kind` and `linkScheme` in
  `settings.json`, so another service can be added and a computer without
  the app can make links.
  **Changed 2026-12-31 (one skeind per machine, O3):** once the link
  scheme comes from the build, `linkScheme` is not needed for links.

## Slices

Each slice is one room and one child issue of #587. The structured
session rework tracked as #964 and #946 has landed (PR #1095). It changed
the structured session start and resume code, and slice 2 builds on that
code as it is now. The slices are numbered in build order.

1. **Wire types and the store.**
   Scope: `Approval`, the `approvals` request group, golden tests, the
   in-memory store with tombstones, the event, client kind in the request
   context, the remote-scope claim, the `Answerer` type, and the refused
   names `answer_approval`, `allow` and `deny` in the agent API.
   Files: `crates/skein-proto/src/approvals.rs`, `request/`, `lib.rs`;
   `crates/skein-daemon/src/approvals/`, `dispatch/approvals.rs`,
   `dispatch/context.rs`, `dispatch/remote_scope/`,
   `transport/connection.rs`, `agent_api/mcp.rs`.
   Depends on: none.
   Acceptance: a two-thread test where exactly one answer wins; a test of
   the `list` watermark against events; a late answer gets
   `already_answered`; the refused names have tests.
2. **Structured dialogs on the store.**
   Scope: feed the store from `StructuredPermissions`; route both answer
   requests through it; the remote once-kind limit; the `acp` summary; the
   event form of `options` (`optionId` and `kind` only, names from `list`
   and `get`).
   Check with the pinned adapter whether `rawInput` is sent, and whether
   its `toolCallId` is the transcript's `tool_use` id (for `applied`; if
   not, `unknown`).
   Files: `structured/permissions.rs`, `structured/events.rs`,
   `acp/wire.rs`, `dispatch/structured.rs`, `app/src/structured/api.ts`.
   Depends on: 1.
   Acceptance: answering through either request gives one winner; a
   `Remote` origin picking an always-kind option is refused `local_only`
   through either; no event carries an option name.
3. **The blocking Claude hook.**
   Scope: the hook, the new route, the summary, correlation, the release
   rules wired to the adapter and phase signals, `terminalTouched`,
   `applied`, `approvals.enabled`, the caps.
   Files: `harness-config/claude-plugin/hooks/hooks.json`,
   `agent_api/http/`, `agent_api/http.rs`, `agent_api/phase_tap.rs`,
   `harness_events_claude/`, `harness_phase/`, `spawn_settings.rs`,
   `crates/skein-daemon/src/harness_runner/` (harness stop and restart),
   a `crates/skein-daemon/src/room_store/` observer for room archive (as
   `agent_api/token_lifecycle.rs` does), wired in `daemon.rs`,
   `lifecycle.rs` (skeind stop), `docs/agent-api.md`.
   Depends on: 1.
   Acceptance: route tests for answer, terminal first, detach (hook
   timeout, so the connection closes), exit, skeind stop, room archive,
   disabled and the caps; end-of-turn withdrawal, also with delegated work
   outstanding; subagent exit; session switch; two dialogs on one harness,
   where an unrelated tool result releases neither; `terminalTouched`; `applied` yes, no and
   unknown. A live check on Windows and macOS repeating the experiment
   table with Skein's own hook, including one subagent dialog, two dialogs
   at once, a long wait, skeind going away while the hook waits, and
   whether the `tool_use` row is on disk when the hook fires.
4. **Observed sources.**
   Scope: keep `permission`/`patterns` and `action`/`resources`; open and
   resolve opencode and Hermes records, not answerable.
   Files: `harness_events_opencode/`,
   `crates/skein-harness/src/opencode/`, `agent_api/http/hermes_hooks.rs`,
   `approvals/`.
   Depends on: 1.
   Acceptance: fixture tests for v1, v2 and Hermes open and resolve one
   record each; a `smart` request opens none; `answer` is refused
   `not_answerable`.
5. **Audit table.**
   Scope: `approval_log`, the write on resolve, the shutdown write, prune.
   Files: `crates/skein-daemon/src/db/`, `approvals/`, `lifecycle.rs`.
   Depends on: 1.
   Acceptance: one row per resolution path; `applied` written and updated
   once, and set to `unknown` at the next start after a crash; no summary or message in the table; prune keeps 2,000.
6. **Notifier.**
   Scope: the trait, the worker, ntfy, the secret file, the `notifier`
   requests, `skeind notifier`, settings, and the link scheme
   (`--link-scheme`, passed by the app's launcher, and `linkScheme`).
   Both change once O3 of one skeind per machine lands (see "ntfy").
   Files: `crates/skein-daemon/src/notifier/`, `dispatch/notifier.rs`,
   `crates/skein-daemon/src/spawn_settings.rs`,
   `crates/skein-proto/src/`, `crates/skeind/src/cli/`,
   `crates/skeind/src/args.rs`, `crates/skeind/src/run.rs`,
   `app/src-tauri/src/daemon_proc.rs`.
   Depends on: 1.
   Acceptance: a failing and a hanging fake notifier leave the hook path
   untouched; a push is sent with no client; a push from a skeind started
   by the app carries a link; the secret appears in no reply and no log
   line.
7. **Timeout policy per room.**
   Scope: the `Room` field, `PatchRoom`, the default in settings, the
   deadline worker.
   Files: `crates/skein-proto/src/rooms.rs`, `room_store/`, `approvals/`,
   `spawn_settings.rs`.
   Depends on: 1, 2, 3, 6.
   Acceptance: one test per mode, including auto-deny, driven by an
   injected clock; `renotify` uses a fake notifier.
8. **Desktop client.**
   Scope: an approvals mirror keyed by daemon (as
   `app/src/phaseMirror.ts` keys phase), the pending list and answer UI,
   the `&approval=` link, settings for the policy, and the notifier
   settings (local daemon only, D11) and status.
   Files: `app/src/`, `app/src-tauri/src/open_request/`,
   `app/src-tauri/src/commands/`.
   Depends on: 1, 2, 3; notifier status on 6, policy on 7.
   Acceptance: vitest for two daemons with the same ids; the user checks a
   screenshot of the new UI, since the pre-commit gate renders nothing.
9. **Docs and release notes.**
   Scope: `remote-mode.md`, the per-folder CLAUDE.md files, the protocol
   note for the release.
   Files: `docs/`, the per-folder `CLAUDE.md` files.
   Depends on: all.
   Acceptance: the release notes text names the old and new protocol
   numbers.

Later, outside this phase: answering opencode, the mobile client (#589),
APNs and FCM, A2A (#941).

## Risks

- **Subagent and multi-dialog behaviour is untested.** The experiment
  covered one Bash dialog at a time. Slice 3 checks both live.
- **The hook timeout maximum is undocumented.** 86400 (D8) is not verified.
- **Claude Code can change hook behaviour between versions.** The
  contract is upstream's. `approvals.enabled` is the way back.
- **A 24 h curl under Git Bash on Windows is untested.**
- **A background subagent's dialog may not show at the desk** while the
  hook waits (upstream report, unverified).
- **Correlation is unverified** (see "Release rules"). Two identical
  calls can also be attributed to each other.
- **An answer may not have applied** (`applied: no` or `unknown`).
- **A stray digit in the terminal** marks records touched, which stops
  their pushes and auto-deny.
- **Re-opening `permission` can notify again** after an unrelated result.
- **The daemon must see the hook disconnect.** `detached` assumes the
  server drops the held handler when the curl goes away. Slice 3 tests
  it.
- **opencode facts come from source reading only.**
- **ntfy cannot withdraw on iOS.**
- **The structured permission requests from a paired device** were read
  from the claims table, not tried over the network.

## Acceptance mapping

| #587 acceptance item | Satisfied by |
| --- | --- |
| With no client attached, a permission request produces a push and a record in the event stream; answering from any client unblocks the hook | Slices 1, 3 and 6; answered from the UI in 8 |
| Two clients answering at once: exactly one wins, the other is told so | Slices 1 (two-thread test) and 2 (both structured entry points) |
| Timeout policies each have a test, including auto-deny | Slice 7 |
| A notifier outage does not block or fail the hook | Slice 6 (failing and hanging fake), over slice 3 |
| `cargo test --workspace` and `cargo test --manifest-path app/src-tauri/Cargo.toml` pass | Every slice |

#587's two open questions:

| Question | Answer |
| --- | --- |
| What does the push contain? | D3 and D9: room, tool and harness names and a link |
| What about opencode? | D1: shown and pushed now, answered in a later slice |
