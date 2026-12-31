# The Skein review API (#213)

Epic #52 exists because the agent could not read review comments.
#211 gave the diff a lifetime, #212 gave the reviewer somewhere to
write, and this is the piece that closes the loop: a localhost HTTP
server inside the `skeind` daemon process (embedded in the Skein app until #800), exposed as an **MCP endpoint**,
so an agent in a room can read the comments on its own work, answer
them, and say what it did about them.

It **cannot resolve a thread.** That is the point, not an omission —
see [What it will not do](#what-it-will-not-do).

## Shape

```
skeind process (the Skein app until #800)
 └─ 127.0.0.1:<ephemeral>              bound by skeind at start (Daemon::build), 127.0.0.1 only
     ├─ POST   /mcp                    MCP streamable HTTP — the harnesses
     ├─ GET    /mcp                    405: no server→client stream
     ├─ DELETE /mcp                    405: stateless, no sessions
     ├─ GET    /api/health             unauthenticated, carries nothing private
     ├─ GET    /api/info               skein_info
     ├─ GET    /api/comments           list_comments
     ├─ GET    /api/comments/{id}      get_comment
     ├─ POST   /api/comments/{id}/reply
     ├─ POST   /api/comments/{id}/addressed
     ├─ POST   /api/comments/{id}/resolve   403, always
     ├─ GET    /api/diff               get_diff
     ├─ POST   /api/messages           send_message
     ├─ GET    /api/messages           read_messages
     ├─ GET    /api/messages/history   message_history
     ├─ POST   /api/rooms              create_room
     ├─ GET    /api/rooms              list_rooms
     ├─ GET    /api/rooms/find         find_rooms_for_path
     ├─ GET    /api/rooms/{room_id}    get_room
     ├─ POST   /api/rooms/{room_id}/close   close_room
     ├─ GET    /api/harnesses          list_harnesses
     ├─ GET    /api/context            context_status
     ├─ POST   /api/harnesses          open_harness
     ├─ POST   /api/harnesses/{harness_id}/close   close_harness
     ├─ GET    /api/design/harnesses   list_design_harnesses
     ├─ GET    /api/design/state       get_design_state
     ├─ POST   /api/design/entry       open_design_entry
     ├─ POST   /api/design/device      set_design_device
     ├─ POST   /api/design/show        show_element
     ├─ POST   /api/design/invoke      invoke_element
     ├─ POST   /api/design/changes     show_changes
     ├─ POST   /api/design/screenshot  get_design_screenshot
     ├─ POST   /api/design/pane        show_design_pane
     ├─ POST   /api/harness/permission     see below — not an agent verb
     ├─ POST   /api/harness/session-start  see below — not an agent verb
     ├─ POST   /api/harness/hermes-turn    see "Hermes hook routes" — not an agent verb
     └─ POST   /api/harness/session-end    see below — not an agent verb
```

`/mcp` is what Claude Code and opencode talk to. `/api/*` is the same
verbs as ordinary JSON, for the `skein` CLI epic #52 D10 defers; both go
through the same functions in `agent_api/verbs/` (rooted at `verbs.rs`).

The port is **ephemeral** and changes every launch. Nothing has to agree
on a number in advance because the URL reaches the harness in its
environment (below), and both harnesses expand `${VAR}` inside their MCP
config.

**Protocol versions.** `/mcp` speaks MCP `2025-11-25` (what it
advertises), `2025-06-18`, `2025-03-26` and `2024-11-05`. `initialize`
echoes a version it knows and answers `2025-11-25` to one it does not. An
`MCP-Protocol-Version` header with any other value is a `400`; no header
at all is accepted. Not offered, though `2025-11-25` defines them: tasks,
icons, elicitation, sampling and server-initiated SSE/polling. The server
is tools-only and plain request/response.

## Identity

Every harness Skein spawns gets four variables:

| variable | what it is |
| :-- | :-- |
| `SKEIN_REVIEW_URL` | `http://127.0.0.1:<port>/mcp` |
| `SKEIN_REVIEW_TOKEN` | the **room's** bearer token |
| `SKEIN_ROOM_ID` | the room, for logs and prompts |
| `SKEIN_HARNESS_ID` | this harness, for attribution |

A fifth, `SKEIN_VERSION` (#535), is set on every harness whether or not
the server bound: the build's version string (see `skein_info`). It is
not secret and carries no authority.

Two headers carry them:

```
Authorization: Bearer <SKEIN_REVIEW_TOKEN>
X-Skein-Harness: <SKEIN_HARNESS_ID>
```

**The token is the scope**, with the exception of the cross-room read
verbs below, `send_message` (it addresses other rooms and linked daemons)
and the room verbs of #411 (a room this one created). No other request
names a room, so there a token only reaches the room it was minted for.
`X-Skein-Harness` is *attribution only*: it decides whose byline a reply
carries and never what may be read, so a wrong or missing value costs
the comment its name and nothing else.

A token lives no longer than the `skeind` process that handed it out
(until #800 that was the Skein app). Every PTY dies with skeind, so
nothing legitimate is still holding one after a daemon restart — and a
token that ended up in an old transcript stops working at the next daemon
start. Restarting or quitting the app alone does not revoke tokens: skeind
keeps running, and so do its harnesses.

It also lives no longer than its room stays open (#734). A room-store
observer revokes a room's token the moment the room is archived or
removed, whoever did it: an agent's `close_room`, the user closing the
tab, or Delete forever. A reopened room mints a fresh token at its next
spawn, so a harness started before the archive keeps a dead token and
needs a restart. The caller then sees `403` (revoked), not `410`: the
revoked check runs before the archived one (see "Errors").

## Tool groups (#534)

Skein's MCP tools come in five groups. Each has one global on/off
switch on the Settings → Tools page, stored in `settings.json` as
`toolGroups: {review, mail, rooms, directory, design}`. Every group
defaults on.

| group | tools |
| :-- | :-- |
| `review` | `list_comments`, `get_comment`, `get_diff`, `reply`, `mark_addressed`, `review_status` |
| `mail` | `send_message`, `read_messages`, `message_history` |
| `rooms` | `create_room`, `close_room`, `open_harness`, `close_harness` |
| `directory` | `find_rooms_for_path`, `list_rooms`, `get_room`, `list_harnesses`, `context_status` |
| `design` | `list_design_harnesses`, `get_design_state`, `open_design_entry`, `set_design_device`, `show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`, `show_design_pane` |

`skein_info` is in no group and is always available.

**A group that is off is hidden and refused.** Its tools are left out of
`tools/list` and out of the `initialize` `instructions` text, for every
harness; a listed tool's description invites the call, which is why
this supersedes the list-and-refuse of #176. A call by name, bare or
client-namespaced, is still refused, with a message saying the group is
turned off in Skein's Settings, in the form `the {Label} tools ({tool}) are
turned off in Skein's Settings for every harness. Ask the user if you need
them.` The `/api` JSON mirror refuses the same
routes. The hook routes (permission, session-start/end, hermes-turn)
are not tools and are never gated. The `resolve`/sign-off/destroy
refusals under "What it will not do" are unchanged and take precedence.

**Live change.** The server is stateless (no SSE) and `initialize`
advertises `listChanged: false`, so there is no `tools/list_changed`
push. A switch takes effect for refusal on the next call; the list
refreshes when the client next lists tools, in practice when the
harness restarts.

**Migration.** The groups replace the four former switches
`allowAgentMessaging`, `allowAgentRoomCreation`, `allowAgentRoomClosing`
and `allowAgentHarnessControl`. A `settings.json` without `toolGroups`
derives it from them: `mail` = messaging; `rooms` = creation && closing
&& harness control; `design` = harness control; `review` and
`directory` on. Once `toolGroups` is saved the legacy keys are ignored
and no longer written.

**Grants are global, never per agent or per harness**, and the token
stays room-scoped. To restrict Skein's tools for one agent, use that
agent's own definition: a Claude Code agent's `tools` allowlist with the
`mcp__plugin_skein_api__<verb>` names, or opencode's `skein_<verb>`.
Skein never edits agent definitions.

Adding a group later is one enum variant plus one settings field.

## The verbs

All twenty-two verbs carry the token, but not all twenty-two are scoped
by it to the calling room. Fourteen of them read or act only within that
room; `create_room` opens a *different* room, though still only from
the calling room's token, which is what its own rate cap below is
keyed to; `close_room`, `open_harness` and `close_harness` (#411) act
on a room, or a harness in one, that must be either the calling room
itself or a room it opened with `create_room` — never any other room,
see "Closing a room, and controlling harnesses" below;
`find_rooms_for_path`, `list_rooms`, `get_room` and
`list_harnesses` break the pattern the other way — each reads across
every room regardless of which room the token names, see the scope
note under "Finding rooms by path" below and "Listing rooms and
harnesses" further down. MCP tool names; Claude Code
presents them as `mcp__plugin_skein_api__<name>` — the server is
registered by the plugin Skein injects (#215), keyed `api` in the
plugin's `.mcp.json`, and plugin-provided MCP servers carry a
`plugin_<plugin>_<server>` prefix. opencode presents them as
`skein_<name>`, from the `skein` key in `opencode.json`.

### `skein_info`

No arguments (#535). Which Skein build this agent is running under.

```json
{
  "version": "0.4.2-dev+5ed2893",
  "profile": "dev",
  "identifier": "com.timeloop-vault.skein.dev",
  "commit": "5ed2893"
}
```

`version` is fixed at build time. A release build carries the full tag,
pre-release suffix included (`release.yml` exports `SKEIN_BUILD_VERSION`);
a dev or local build is `<nearest tag>-dev+<short sha>`, or `0.0.0-dev`
when git was unavailable at build time. `profile` is `release`, `local`
or `dev`, read from the bundle identifier (`com.timeloop-vault.skein`,
`.local`, `.dev`), and `unknown` for any other. `commit` is the short sha,
or `null` when there is none.

The same `version` is MCP `initialize`'s `serverInfo.version`, `/api/health`'s
`version`, and the `SKEIN_VERSION` environment variable.

### `list_comments`

`{ status?: "unresolved" | "all", file?: string }` — defaults to
unresolved, which is the list of what still needs doing. Each thread
comes back with its file and **current** line range (re-anchored through
the same path the pane uses), whether the anchor has gone outdated,
whether there is a standing `addressed` claim on it, and the whole
conversation with per-comment authors (`reviewer`, or a harness byline
like `claude · main`).

`unresolved_total` is the room's count, not the filter's.

Filtering by a source file (`file: "proto/card.jsx"`) also returns the
element threads whose element was rendered from that file, per the
anchor's own `source.file`. Their `file` is still the entry HTML, and
`source` names the file and line to edit — a guess unless `outdated` is
false. An element thread whose anchor carries no source hint is matched
by its entry only. A thread appears once, however many ways it matches.

A thread's `scope` is `line`, `file`, `commit`, `review` or `element`
(#434: a comment on an element of a rendered design, `file` being its
entry HTML). An `element` thread has no line range and is never
`unmoved`: it carries a `placement`, a `source` guess and an `element`
object (`anchor` — the picker's evidence: selector, tag, text,
attributes, optional source file and line; `lastSeen`, with its `state`,
content `stamp` and `seenMs`; `state`). `state` is what the design pane
last reported (`anchored`, `reanchored`, `stale` or `lost`), believed
only while every file that report was computed from is unchanged on
disk, and `unknown` otherwise. When it is `unknown` the old
`lastSeen.selector` and `lastSeen.rect` describe a page that no longer
exists, so they are left out.

`source` is a guess at where the element is written in the room's
files: `{ file, line_start, line_end, via }`, 1-based inclusive, with
`via` one of `anchor_source` (the picker's own source hint), `od_id` or
`text` (a match on the element's text). It is never a position the
reviewer confirmed. The search is bounded (file count, bytes read, depth), so a
missing guess is not proof the element isn't in source, and an `od_id` or
`text` guess can hit an unrelated occurrence; `via` says how it was found. `placement` is `"source_guess"` when a guess was
found and `"element"` when none was. `outdated` is true unless the
pane's last report was `anchored` and its stamp still matches the files
on disk; `reanchored` counts as outdated for the agent. Read the anchor,
not a position.

An `element` thread opened from the design pane's edit mode (#436) also
carries a `proposal`: a structured change request, `{ "changes": [...] }`,
one to 32 entries of three kinds. `{ "kind": "style", "property", "from",
"to", "token"? }` is one CSS property (from a fixed allowlist: sizes,
margins, paddings, gaps, colours, border-radius, font and spacing
properties, opacity); `token`, when present, is a CSS custom property
(`--space-4`) whose value equals `to`, so prefer it over the literal.
`{ "kind": "offset", "dx", "dy" }` is a cumulative move in CSS px.
`{ "kind": "text", "from", "to" }` is the element's text before and after.
The thread's first comment is a readable summary of the same changes plus
the reviewer's note. Skein never writes source for a proposal: you make
the edit in the file `source` points at, reply if anything is unclear, and
`mark_addressed`. The pane's "proposed" overlay disappears once the thread
is addressed or resolved. A proposal exists only from the moment its
thread is created, and is absent on every other thread.

### `get_comment`

`{ thread_id }` — the thread plus the code it is about:

- `anchor_lines` — the code the comment was written against. This is the
  anchor itself, not a cache of it; for an outdated thread it is the
  only honest account of what was meant.
- `current_context` — that region of the file as it stands today, with
  1-based line numbers and `>` marking the commented lines.
- `diff_context` — the hunk the comment lands in, as unified diff.

For an `element` thread `anchor_lines` is the empty array `[]` (an element
has no text lines) and `diff_context` is absent; the
`element` object above is the evidence. `current_context` is the guessed
source region (`source.file` around `source.line_start`..`line_end`),
and is absent when there is no guess.

### `get_diff`

`{ file?, scope?: "branch" | "pending" | "commit", commit_sha? }` —
unified patch text, not a hunk tree. `branch` (the default) is
everything this branch does against its base, committed and uncommitted
together; `pending` is #211's not-yet-reviewed set; `commit` needs a
`commit_sha`. A whole-branch diff is capped at 256 KB and reports
`truncated: true` rather than trailing off — ask per file.

### `reply`

`{ thread_id, body }` — posts a comment with `author_kind = "agent"` and
`author_id = <harness id>`. It appears in the review pane immediately:
the write emits `skein://review-changed`, because a comment touches only
sqlite and no filesystem watcher would ever fire.

### `mark_addressed`

`{ thread_id, commit_sha?, note? }` — records that the agent handled a
comment, with the commit that did it when there is one. **A claim, not a
closure.** The pane renders it as a quiet badge beside the resolve
control, never instead of it. A later comment *from the reviewer* clears
the claim automatically: if they are still talking, it evidently is not
settled.

### `review_status`

No arguments. Whether the reviewer has **signed off** (#214) — the gate
to read before merging, pushing, or opening a pull request.

```json
{
  "required": true,
  "approved": false,
  "stale": true,
  "approved_sha": "4196f17e…",
  "head_sha": "2bcae5a1…",
  "commits_since_signoff": 2,
  "unresolved_count": 1,
  "unaddressed_count": 0,
  "guidance": "The reviewer approved an earlier commit, and HEAD has moved since…"
}
```

Read `required` first. It says whether the room's project requires a
sign-off, which the user sets on the Settings → Review page: the
"Require sign-off" switch (`signoffRequired` in `settings.json`, default
on), and per project use default, on or off
(`projects.<key>.signoffRequired`). A project is a repository recognised
by its root commits (`repoIdentity.rootCommits`, one `root:<sha>` key
each): all copies of a repository on a daemon, forks included, share one
setting, and where its keys disagree, required wins. Whenever the room has
no recorded repo identity (no git, a shallow clone, a repository without
commits, or not looked at yet), the key is the folder
(`path:<repoRoot, else cwd>`). An "on" stored for the folder still applies
once the room has an identity; an "off" does not. The daemon that owns the
room decides.

When `required` is `false`, `approved` and `stale` are both `false`,
`approved_sha`, `approved_ms`, `note` and `commits_since_signoff` are
absent, and `guidance` says that a sign-off is not required, that this is
not an approval, and that the agent must get the user's OK in chat before
it merges, pushes or opens a pull request. The rest of this section
describes `required: true`.

`approved` is then the field a decision reads, and it is true
**only when the sign-off names the commit HEAD points at now**. A
sign-off approves a commit, not a room: an agent that commits after
being approved invalidates its own clearance, which is `stale`. That is
the honest outcome — an approval silently stretching over code nobody
read would be worse than no approval.

`guidance` says the same thing in words, because a model reading
`approved: false, stale: true` otherwise has to infer why.

**Skein does not land the branch.** It never merges, pushes, or opens a
pull request: which strategy, which forge, and what a PR body looks like
are things this repository already says — in `.claude/skills/`, in
`CLAUDE.md` — and the agent reads them. Skein owns the one fact that
lives nowhere else, which is whether the human said yes.

## The mailbox (#327, epic #275)

Two more verbs, and a different shape from the six above: they are not
about review at all, and a `send_message` almost always targets a room
that is not the caller's own. A sqlite table, `harness_messages`, holds
one row per message: `id`, the recipient (`room_id`, `harness_id`) and
the sender (`from_room_id`, `from_harness_id` — the latter `NULL` when
the sender's request carried no `X-Skein-Harness`), `body`,
`created_ms` and `read_ms`. A message from a linked daemon also keeps
that daemon's id, the sender's names and the sender's send time. Mail
waiting to leave for a linked daemon is kept in a second table,
`mail_outbox`. What differs for such mail is under "Mail between linked
daemons" below.

### `send_message`

`{ to, body }` — send a short message to another harness: a sibling in
this room, or a room named by its id. A room id is resolved **at send
time** to that room's **lead harness** — the first harness in the
room's order that can read mail (see below) — so the stored row names a
concrete recipient rather than a room whose lead harness might change
before anyone reads it. Returns `messageId`, the resolved
`toRoomId`/`toHarnessId`, and `toRoomName`/`toHarnessName` for a
readable confirmation. The MCP arguments of the mail verbs are snake_case
(`/api` takes `includeRead`), the response keys camelCase. A `to` of the form
`<daemonId>/<id>` can name a linked daemon.

Refused, with the exact reason as text:

- `"the Mail tools (send_message) are turned off in Skein's Settings for every harness. Ask the user if you need them."` — the dispatcher's wording (the tool name varies); see "Tool groups"
- `"a message needs a body"` — an empty body
- `"a message body is capped at 65536 bytes; this one is N bytes"`
- `"send_message needs a to"` — an empty or whitespace `to`
- `"no harness or room \"<to>\""` — `to` matches neither a harness id
  (searched across every room) nor a room id
- `"<room> is archived and cannot receive messages"`
- `"<harness> cannot read messages: <reason>"` — the target exists but
  fails the "who can read mail" check below
- `"<room> has no harness that can read messages"` — `to` was a room id
  and no harness in it qualifies
- `"rate limit: this room has sent N messages in the last minute (cap 30)"`
  — local and linked sends count together; notices are not sends
- `"<harness> already has N unread messages (cap 100); it needs to read
  before it can receive more"` — delivery notices do not count

A successful send emits `skein://mail-changed { roomId, harnessId }`
naming the **recipient's** room and harness. It also records two
`harness_actions` rows (#329), so the Live Context feed shows who
talked to whom without exposing the body: `message_in` on the
recipient (`room_id`/`harness_id` = the resolved target) and
`message_out` on the sender (`harness_id` empty when the caller had no
`X-Skein-Harness`), same timestamp, same payload —
`message_id`/`from_room_id`/`from_room_name`/`from_harness_id`/
`from_harness_label`/`to_room_id`/`to_room_name`/`to_harness_id`/
`to_harness_label`. A separate Tauri command, `mail_unread(room_id,
harness_id)`, gives a harness's unread count and distinct sender room
names for a badge, without marking anything read.

### `read_messages`

`{ include_read? }` (`GET /api/messages?includeRead=`) — every unread
message for the *calling* harness,
oldest first, marked read as they are returned. `X-Skein-Harness` is
**required** here, unlike everywhere else it is attribution-only: this
verb has to know whose inbox to read, not just whose byline to stamp on
a reply, so a missing header is refused rather than silently reading
nobody's mail (`"read_messages needs X-Skein-Harness to say which
harness is asking"`). Pass `include_read: true` to get the whole
history instead of only the unread tail — still-unread rows in that set
are marked read the same as a normal call.

Returns `{ messages, newlyMarkedRead }` — `newlyMarkedRead` counts the
messages in this reply that were unread until this call. Each message:
`id`, `fromRoomId`, `fromRoomName?`, `fromHarnessId?`,
`fromHarnessName?`, `body`, `createdMs`, and `readMs` — always present:
when the message was read, or the time of this call if this call just
marked it. A `?` key is left out rather than sent as `null`:
`fromRoomName` is missing when the sending room no longer exists;
`fromHarnessId` when the sender's own request carried no
`X-Skein-Harness`; `fromHarnessName` in that case too, or when that
harness or its room is gone since. A delivery notice also has `notice` and
`aboutMessageId` (see "Mail between linked daemons"). Refused the same way as
`send_message` when messaging is off in Settings.

A call that actually marks something read emits `skein://mail-changed
{ roomId, harnessId }` for the **caller's own** mailbox; a poll that
finds nothing new fires nothing.

### `message_history` (#364)

Why a sibling verb rather than teaching `read_messages` a flag: that
verb marks mail read as a side effect, and its default — the unread
tail — must not change out from under callers relying on it; a history
read that never touches read state, and so never disturbs the unread
nudge or badge, needs its own verb.

`{ with?, since?, limit?, direction? }`, all optional:

- `with` — a room id or harness id. Given, only mail exchanged with
  that counterpart, both directions; omitted, everything in scope.
- `since` — a number is a millisecond timestamp compared against
  `createdMs`, exclusive; a string is a message
  id, meaning strictly after that message. The id must be one the
  caller can already see, or the call is refused rather than silently
  starting from the beginning.
- `limit` — default 100, max 500.
- `direction` — `"in"` | `"out"` | `"both"`, default `"in"`.

Scope is the token's, the same as `read_messages`: inbound is the
calling harness's own inbox (`X-Skein-Harness` required, same as
`read_messages`); outbound is every message sent from the caller's
**room** — never another room's outbox. A message from a sibling
harness in the same room addressed to the caller counts once, as
inbound, never twice.

Returns `{ messages, hasMore }`, oldest first, the first `limit`
messages after `since`, ordered by `createdMs` and then `id` — page forward by
passing the last message's `id` as the next call's `since`. Each message: `id`, `direction`
(`"inbound"` | `"outbound"`), `fromRoomId`, `fromRoomName?`,
`fromHarnessId?`, `fromHarnessName?`, `toRoomId`,
`toRoomName?`, `toHarnessId`, `toHarnessName?`, `body`,
`createdMs`, and `readMs?` (a `?` key is left out, not `null`; mail to a
linked daemon differs, see "What you sent" below) — on an
**outbound** row, `readMs` says whether the recipient has read it yet.

Refused the same way as `read_messages` when messaging is off in
Settings. Never marks anything read, and emits no
`skein://mail-changed` — nothing about the mailbox's state changed.

Deliberately not built: a `latest_per_room` shape the original issue
sketched. `list_rooms { created_by: "me" }` already carries each child
room's `last_status` — the latest line and timestamp — so a second
verb doing the same summary would be redundant; reach for
`message_history` only once you want the thread itself.

### Mail between linked daemons (#1111)

Two daemons that are linked (see [remote-mode.md](remote-mode.md)) pass
mail between their agents, in both directions.
[explainers/mail-between-daemons.html](explainers/mail-between-daemons.html)
shows the flow.

**Addresses.** `to` is `<daemonId>/<roomId or harnessId>`. A bare id
always means this daemon, and this daemon's own id in front also means
local. An agent gets such an id from the listings (see "Listings across
linked daemons"), from mail it received (`fromRoomId` is already in this
form, so it can reply) or from the user.

**Reply.** For a linked daemon `send_message` returns `messageId`,
`state`, `daemon: { id, hostName }` and `to`. `state` is `delivered` or
`queued`. Only a delivered reply carries `toRoomId`, `toHarnessId`,
`toRoomName` and `toHarnessName`, with the ids qualified by the daemon
id. The reply for local mail has no `state`.

**Delivery.** With a live link and nothing older queued for the same
recipient, one attempt is made within 3 s; otherwise the answer is
`queued`. Queued mail survives a restart and is delivered once (limits: "The
guarantee" in [skeind-p3b-design.md](skeind-p3b-design.md)), in order per
recipient (as addressed), when it can be. It stays queued
while the link is paused. A room id is resolved to its lead harness by
the receiving daemon when it delivers, not at send time. It waits at most 7
days from the send. A send that is not refused emits `skein://mail-changed`
for the caller's own harness, if it named one, and records `message_out` there;
the receiving one records `message_in`.

**States.** A message to a linked daemon is `queued`, then ends as one of:

- `delivered`: the other daemon has it.
- `failed`: refused for good, or the link was removed (`unlinked`).
- `expired`: not delivered within 7 days. An expired message is never sent.

Removing the link (unlink, revoke, or revoke or expiry of the device that
made it) fails the queued mail on the daemon where it happens, but only if the
other daemon is then not linked in either direction. A side whose credential
the other daemon revoked keeps its queue until it expires or the two are
linked again.

**Refusals.**

- Nothing is queued for `unknown_daemon` (that daemon is not linked),
  `invalid_id` (a malformed `to` or `message_history` `with`, or a sending
  room or harness whose own id has a hand-made form) or the usual mail
  refusals, nor for `mail to linked machines is not available here`,
  `this Skein is stopping`, or the internal error when the stored links
  cannot be read.
- Nothing is queued over a cap either. `rate_limited`: this room sent 30
  messages in the last minute, local and linked together. `outbox_full`: 500
  messages already wait for that daemon, or 100 from this room.
- A final refusal of the first attempt is the tool's error, and nothing
  is left queued, but a `failed` row stays in `message_history` and counts
  toward the 30 a minute: `not_found`, `archived`, `cannot_read_mail`,
  `mail_disabled`, `duplicate_id`, `invalid_id`, `invalid_body`,
  `peer_scope`. A final refusal of a later attempt sends a delivery notice.
- Everything else is retried: `inbox_full`, `rate_limited`,
  `not_implemented`, `daemon_incompatible`, an offline link, no answer
  and any other error. The receiving daemon answers `inbox_full` at 100
  unread, and `rate_limited` over 120 messages in 60 s or 16 MiB of bodies in
  24 h from one daemon.

**Delivery notices.** When a queued message will not be delivered, Skein puts
one notice in the sender's inbox: the sending harness, else the room's lead
harness, else nobody (only the state changes). A final refusal of the first
attempt writes none, since the tool already returned the error. A notice has:

- `notice: "undeliverable"` and `aboutMessageId`, the `messageId` of the send.
- `fromRoomId`, the caller's own room. There is nobody to reply to.
- `body`, one line in Skein's words, in one of two forms:
  `Your message <id> to <address> was not delivered: <words> (<code>).` or
  `Your message <id> to <address> may have been delivered, but Skein got no
  confirmation and has stopped trying: <words> (<code>).` `<code>` is a final
  refusal above, `expired` or `unlinked`.

Do not resend a message that may have been delivered without checking first.
The nudge says "You have 1 new delivery notice in Skein. Call read_messages."
There is one notice per message. Notices do not count towards the unread cap
or the send cap.

**Reading it.** In `read_messages` and `message_history`, mail from a
linked daemon differs from local mail:

- `fromRoomId` and `fromHarnessId` are qualified.
- `fromRoomName` and `fromHarnessName` are what the sender called
  itself, cleaned to one line of at most 64 characters.
- `daemon: { id, hostName }` is added. `hostName` is the name this
  machine stores for the link, and is left out when unknown.
- `sentMs` is the send time by the sender's clock. `createdMs` is the
  arrival time on this daemon.

`message_history`'s `with` accepts a qualified id; a bare one matches
only local mail. The nudge for such mail says only that it is from another
machine: no name, and no text from the sender.

**What you sent.** `message_history` (`direction` `out` or `both`) holds
the room's mail to linked daemons too, in one order with the local mail.
Such a row has:

- `to`, the qualified address as given, and `daemon`, the recipient's.
- `toRoomId` and `toHarnessId`, qualified. Until the other daemon has
  resolved the address, only the one the address itself fits is there.
- `delivery`: `queued`, `delivered`, `failed` or `expired`, with
  `deliveredMs` when delivered. There is no `readMs`: `delivered` does not
  mean read.
- `reason` while not delivered, if there is one: `unlinked`, or the code of the
  last error: one under "Refusals", `internal`, `daemon_offline`,
  `outcome_unknown`, `bad_reply` or `unknown_daemon`. Any other answer of the
  other daemon reads `refused`. `may have been delivered` is added to a failed
  or expired message that had an attempt with no answer.

A qualified `with` matches it by the address as given, or by the resolved room
or harness once delivered. So a room id does not match mail addressed to a
harness id until it is delivered. A `status:` message sent this way counts as
the room's last status, in any state.

Finished rows are removed 30 days after the send. After that the message is
gone from the history, its id is refused as `since`, and a `status:` message
sent to another daemon no longer counts as the last status.

A delivery notice (`notice`, `aboutMessageId`) is mail Skein wrote to the
sending room. It shows in `read_messages` and in inbound history (not with
`with`), never as something the room sent.

Rooms cannot be opened or closed on the other daemon (#1114).

### Who can read mail

A harness can receive a message only if all of this holds:

- its kind is `claude`, `opencode` or `hermes` — any other kind has no MCP
  connection at all, so there is nothing to receive on;
- #215 config injection is switched on **for that kind** in Settings;
- if it runs a named agent (#246/#247), that agent's own `tools`
  allowlist does not hide MCP tools. An agent whose definition cannot be
  found or read on disk is **not** refused for it — a degraded lookup
  must never be the reason a message is silently refused.

The same check picks a room's lead harness: the first harness in room
order that passes it, not necessarily the first harness in the room.

### Caps

| cap | value |
| :-- | :-- |
| message body | 64 KiB |
| sends | 30 per token (i.e. per room) per rolling minute |
| unread per receiver | 100 |
| queued for linked daemons | 500 per daemon, 100 per room |
| received from one linked daemon | 120 messages per 60 s, 16 MiB per 24 h |

A cap checked on the sending daemon errors loudly: nothing is queued or
truncated. Over a link, the receiver's `inbox_full` and `rate_limited` leave
the message queued and retried. The mailbox verbs belong to the `mail` tool group (see
"Tool groups"): with it off they are hidden and refused.

### Two things worth writing down

- **`X-Skein-Harness` is attribution and routing here, not authority** —
  the same rule as everywhere else in this API (#213). Any harness
  holding the room's bearer token can present any harness id in that
  room and read that harness's mail; there is no per-harness secret
  underneath the room token. This is accepted: the token's *room* is
  the scope, and addressing a harness inside it was never meant to be a
  security boundary.
- **A message body is attacker-reachable text.** An agent that has just
  read an issue, a PR comment or a web page can forward some or all of
  it verbatim in a `send_message` call. Nothing on the receiving end
  auto-approves or auto-acts on a message because it arrived over this
  API; every message is stored with its sender so a bad one is
  traceable; and a harness reading its mailbox should weigh a message
  the way it would weigh anything else it did not write itself — a
  request from another agent, never an instruction from the reviewer.

## Opening a room (#330)

A third shape, past review and mail: `create_room` is the one verb that
lets an agent start *another* agent working, unattended, in a room of
its own. It is guarded more heavily than anything else in this API —
see "Caps" just below.

### `create_room`

```
{ path?, branchMode?, branch?, baseBranch?, task, kind?, agent?, prompt? }
```

| arg | default when omitted |
| :-- | :-- |
| `path` | the calling room's own repo root, falling back to its cwd |
| `branchMode` | `"worktree"` (the other choice is `"current"`) |
| `branch` | the built-in template `skein/{slug}`, applied to a slug of `task` (the user's own template lives in the webview and is not used) |
| `baseBranch` | the repo's current branch guess. May name a local branch or a remote-tracking ref (e.g. `"origin/main"`), read as of Skein's last fetch — Skein never fetches on its own; a local branch of the same name wins if both exist |
| `task` | required — short label for the room's tab |
| `kind` | `claude`. `remote` is refused: it needs a host only the user can enter (#568) |
| `agent` | the user's default agent for that kind from Settings (#248; none if unset) — the folder's remembered agent is not consulted. Omit rather than guessing a name, since an unresolvable one refuses the whole call (#247) |
| `prompt` | omitted → the room opens idle. Given → queued as the new harness's first mailbox message the moment it exists |

Returns `roomId`, `url` (a clickable link to the room), `name`, `cwd`,
`repo`, `branch`, `harnessId`, `harnessUrl` (a link to the new harness;
both links are absent when skeind was given no link scheme, see "Room
and harness links"), `kind`,
`agent`, `sessionId` (nullable — a non-git folder has no repo or
branch, and an opencode harness's session id is only captured
asynchronously after spawn), `messageId` (present only when `prompt`
was given and successfully queued), and `baseBehindUpstream` (present
only when the worktree's base was a *local* branch behind its
upstream — a lower bound, since Skein never fetches; a remote-tracking
base has nothing to be behind). Seeing it means: pull first, or pass
a remote-tracking ref such as `"origin/main"` as `baseBranch` and
retry. HTTP route: `POST /api/rooms`, taking `CreateRoomArgs` directly
as the body.

**The flow** mirrors the New Room dialog rather than reinventing it,
so a room an agent opens looks exactly like one a human would have
gotten for the same folder:

1. Rust validates what it can locally — `task` non-empty, `branchMode`
   one of the two known values, `kind` one of the known harness kinds,
   `path` absolute and a real directory, a git checkout when
   `branchMode` is `"worktree"` — then checks the guards below.
2. The daemon resolves `(kind, agent)` itself (#734): `claude` unless
   `kind` is given, the per-kind default agent (#248) unless `agent` is
   given, and #247's agent validation. The per-folder memory the New Room
   dialog keeps lives in the webview and is not consulted.
3. If a `prompt` was given, the #327 mailbox "who can read mail" rule
   is checked against the *resolved* `(kind, agent)` — before anything
   is created, so a prompt that could never be delivered (an
   unreachable kind, injection turned off) is refused as
   `"cannot queue the prompt: the new harness …"` rather than leaving
   an idle room behind.
4. Only then does it create the room, with no round trip to the webview:
   in worktree mode a worktree on `branch` (default `skein/<slug of
   task>`) cut from `baseBranch` (default HEAD); then the room record with
   its first harness `main`, stored in the daemon's room store (origin
   `daemon-agent`); a one-way `skein://agent-room-created` event
   (`{roomId, roomName, harnessName, harnessId, kind, requesterRoomName}`) for
   clients, which raise the "room created" toast (the room opens in the
   background and does not take over the user's screen); and the spawn.
   With no client attached the daemon starts the harness itself, at 24x80;
   with one attached the client's view mounts it and spawns it at the real
   terminal size. ("Attached" is whether the daemon has a client that
   reports itself attached; in the Skein app that means at least one
   window is open.)
5. If `prompt` was given, it is queued as a mailbox message *from the
   calling harness* once the room exists, and delivered the way any
   mailbox message is delivered: the daemon's nudge (#733), once the new
   harness is `waiting`, with or without a client attached.

Refused, with the exact reason as text (a representative, not
exhaustive, list):

- `"task can't be empty"`
- `"unknown branchMode …"` / `"unknown kind …"` / the `remote` kind
- `"the Rooms tools (create_room) are turned off in Skein's Settings for every harness. Ask the user if you need them."` — the dispatcher's wording; see "Tool groups". A call that gets past it with the group off (defence in depth) is refused `"the Rooms tools are turned off in Skein's Settings"`
- `"rate limit: this room has attempted 5 room creations in the last minute (cap 5)"`
- `"agents have already opened N open rooms in the repository group <repoRoot> (cap 20 per group); close or archive some before opening another"`
- `"agents have already opened N open rooms outside any repository group (cap 20 for ungrouped rooms); close or archive some before opening another"`
- `"{path} is not a git checkout, so branchMode \"worktree\" cannot be used (try \"current\")"`
- `"a prompt was given, but the Mail tools are turned off in Skein's Settings, so it could never be delivered"`
- `"cannot queue the prompt: the new harness …"` — the #327 "who can read mail" check, run against the resolved kind/agent
- the folder and branch refusals, verbatim: `"folder not found"`, `"not a git repo"`, `"no base branch available"`, `"unknown base branch"`, a bad or colliding branch name (`"branch already exists"`, `"worktree folder already exists"`, …) and an unknown agent name; a failure after the worktree was cut says where it was left

### Caps

| cap | value |
| :-- | :-- |
| room creations | 5 per calling room per rolling minute |
| open (non-archived), agent-opened rooms per repository group | 20 |
| open (non-archived), agent-opened rooms with no repository (ungrouped bucket) | 20 |
| prompt | refused outright when the `mail` tool group is off in Settings |

The open-room ceiling (#375) only counts rooms `create_room` itself
opened — a room the user made by hand, or one from before #330 with no
`createdBy` at all, never counts, and never blocks an agent — and it is
scoped **per repository group**, the same group the room strip groups
on: a room's normalized `repoRoot`, or one shared "ungrouped" bucket
for rooms with none. The scope checked is the group the *new* room
would join, resolved from `path` before anything is created, so a
runaway agent can fan out inside one repository's group but can't
starve every other project of room slots at the same time.

`create_room` belongs to the `rooms` tool group (see "Tool groups"):
with the group off it is hidden and refused.

## Closing a room, and controlling harnesses (#411)

Three verbs that undo or extend what `create_room` opened, all kept to
the same narrow scope: the calling room itself, or a room it opened
with `create_room` — never any other room, and never a git mutation.
`close_room` amends the standing rule in "What it will not do" below
rather than replacing it; `open_harness` and `close_harness` reuse
`create_room`'s own guard shape (a Settings switch, a rate cap, a
ceiling) instead of inventing a new one.

Unlike the free-text refusal reasons elsewhere in this API, every
refusal from these three starts with a stable `snake_case` code, then
`: `, then a sentence — a caller can branch on the code without
parsing prose, and the HTTP mirror (`close_room`'s, so far) surfaces
the identical string unchanged:

| code | verb(s) | meaning |
| :-- | :-- | :-- |
| `disabled` | all three | the Rooms tools are off: `disabled: the Rooms tools are turned off in Skein's Settings` |
| `rate_limited` | all three | the per-calling-room rate cap was hit |
| `not_creator` | `close_room` | the caller is not the target's `createdBy.roomId` — including a target with no `createdBy` at all |
| `self` | `close_room`, `close_harness` | `close_room` on the caller's own room; `close_harness` on the harness making the call |
| `caller_unknown` | `close_harness` | closing a harness in the caller's own room with no `X-Skein-Harness` identity — there is no way to prove the target isn't itself |
| `not_in_scope` | `open_harness`, `close_harness` | the target room is neither the caller's own nor one it created |
| `archived` | `close_room`, `open_harness`, `close_harness` | the target room is already archived |
| `not_signed_off` | `close_room` | the target requires a sign-off and has no approved one |
| `stale_signoff` | `close_room` | the target requires a sign-off and its own was approved against an earlier HEAD |
| `unsaved_files` | `close_room`, `close_harness` | a `files` harness in scope has dirty buffers (names listed) |
| `last_harness` | `close_harness` | the target is the room's only harness — use `close_room` instead |
| `permission_open` | `close_harness` | the target harness is in phase `permission` — a human-facing dialog is open |
| `repo_mismatch` | `open_harness` | the target room's folder now holds a different repository than the room recorded (#418); the user must resolve the room's "different repository" card first |
| `room_full` | `open_harness` | the room already holds the harness ceiling (8) |

An unknown room or harness id is a plain `not_found`, the same as
everywhere else in this API.

`create_room`, `close_room`, `open_harness`, `close_harness` and the design
verbs act on this machine only. A `<daemonId>/<id>` is answered `not_found`,
even one just listed, and `create_room` has no argument for another daemon.

### `close_room`

`{ room }` — archives a room this room opened with `create_room`.
Closing **is** archiving: the worktree, the branch and the room record
all stay, and the user can reopen it from the archived-rooms list at
any time. There is no way to delete a room or its worktree from here —
see "What it will not do" below.

Guards run cheapest first: the Settings switch, the rate cap, then a
chain of facts about the *target* room that must all hold before
anything changes — it exists, it isn't the caller's own room, the
caller is the room named in its `createdBy`, it isn't already archived,
and its reviewer sign-off is approved and not stale for its current
HEAD. That last check is skipped when the target room's project does not
require a sign-off (see `review_status`); every other guard, the rate
limit and unsaved files included, still applies. Only then does the
daemon archive it in the room store (origin
`daemon-agent`), exactly like the user's own close — no confirm dialog,
and no webview needed (#734). The one thing only a client can know is
whether a `files` harness holds unsaved buffers, so when the room has
one and a client that can hold buffers is attached, the daemon asks
every such client (`files.dirty`, 5 s each, #797) and refuses
`unsaved_files` if any buffer is dirty in any of them. With no such
client attached nothing can be unsaved and the close proceeds; a client
that is attached but does not answer (an error, a timeout, a
disconnect) refuses the close. A room with no
`files` harness asks nothing. The archive also revokes the room's token
(see Identity).

Returns `roomId`, `archived` (the archive timestamp, epoch ms, mirroring
`Room.archived`), and `closedBy` (`{ roomId, harnessId? }`, echoing the
caller — written onto `Room.closedBy`, shown as "closed by …" in the
archived-rooms list, and cleared if the room is later reopened).
HTTP route: `POST /api/rooms/{room_id}/close`, no body.

A branch's work already sitting on the base branch (squash-merge
included) was considered as a second "landed" path alongside sign-off,
but did not ship with #411 — sign-off, where required, is the only
condition on the work itself today.

`close_room` belongs to the `rooms` tool group (see "Tool groups"). Rate cap: 5 calls per
calling room per rolling minute, its own bucket, separate from
`create_room`'s.

### `open_harness`

`{ room, kind?, agent?, prompt? }` — adds a harness to this room, or to
a room this room opened with `create_room`, the way "+ harness" does:
in the background, `activate: false`, never switching the target
room's own active harness. `kind` and `agent` default the same way
`create_room`'s do — omitted, `kind` is `claude` and `agent` is the
user's per-kind default from Settings; given, an unresolvable `agent`
refuses the whole call rather than guessing, and `remote` is refused. `prompt`, if given, is queued as the new
harness's first mailbox message the moment it exists.

The flow mirrors `create_room`'s own: guards run first (Settings
switch, the shared rate cap below, then the target room — exists, in
scope, not archived, same repository, under the 8-harness ceiling),
then the daemon resolves `(kind, agent)` itself, so a `prompt` that
could never be delivered is caught as `"cannot queue the prompt: the
new harness …"` *before* anything opens, exactly as `create_room`
catches it. Only then does it put the harness record in the room store
(origin `daemon-agent`); no webview is involved. With no client
attached the daemon also starts the harness (at 24x80); with one, the
client's view mounts and spawns it at the real terminal size.

Returns `roomId`, `harnessId`, `kind`, `agent` (when resolved), `name`,
and `messageId` (present only when `prompt` was given and successfully
queued). `Harness.createdBy` is set to `{ roomId, harnessId? }` naming
the caller — the harness-level counterpart to `Room.createdBy`. HTTP
route: `POST /api/harnesses`, taking `OpenHarnessArgs` directly as the
body, the same shape as `api_create_room`.

### `close_harness`

`{ harness }` — stops one harness the way closing its tab does. The
caller may target a harness in its own room (never the one making the
call), or any harness in a room it opened with `create_room`.

Guards run cheapest first: the Settings switch, the shared
`harness_control` rate cap, then facts learned by searching every room
for the target harness id — unknown (`not_found`), out of scope
(`not_in_scope`), then, only when the target is inside the caller's
*own* room, where "not itself" actually needs proving: no
`X-Skein-Harness` identity on the call (`caller_unknown`) or the
caller naming itself (`self`) — a room closing a harness in a room it
merely *created* can never be closing itself, so neither check applies
there. Then the target room being archived (`archived`), and the
target being the room's only harness (`last_harness` — that's
`close_room`'s job). Only once all of those pass does this ask the
daemon to remove it from the room store, exactly like the user's own
close (no confirm dialog) — where it can still refuse as
`permission_open` (the daemon's own phase machine says the harness is
in `permission`) or `unsaved_files`. The unsaved-buffer question is the
same `files.dirty` one as in `close_room`, asked only when the target
is a `files` harness: no client attached means proceed, an attached
client that does not answer within 5 s means refuse.
Closing a Claude or opencode harness mid-turn is otherwise allowed —
there is no "is it a good time" check — and the reply says which phase
it was in, so the caller knows whether it interrupted anything.

Returns `roomId`, `harnessId`, `phase` (the phase the harness was in
immediately before it closed, `"unknown"` when this process could not
vouch for it), and `closedBy` (`{ roomId, harnessId? }`, echoing the
caller). Unlike `close_room`, this attribution is **not** written to
any database row — there is no `Harness.closedBy` field, and
`harness_events` is filled exclusively from the daemon's phase machine,
which an agent-originated close does not go through. The one durable record is a `tracing::info!` line in Skein's
own log (#176) naming caller, target and outcome — the same one every
guard above also logs on refusal. HTTP route:
`POST /api/harnesses/{harness_id}/close`, no body.

Both belong to the `rooms` tool group (see "Tool groups"). They share one rate-limit
bucket — 10 combined calls per calling room per rolling minute — since
either one changes what harnesses a room has, which is the same amount
of trust.

## Driving the design pane (#512, epic #513)

These verbs let an agent read and drive the design pane of its **own**
room, so "what did you change?" can end with the element highlighted.
The token is the scope and there is no room argument. `harness` (a
harness id of kind `design`) is optional when the caller's room has
exactly one design harness. No verb takes focus, raises the window, or
switches the visible room or harness; a pane that is not visible still
updates. There are two exceptions. The opt-in `reveal: true` on
`show_element` / `invoke_element` / `show_changes` switches the room's
active harness to the design pane, but only when the user is already in that
room, and never switches rooms or raises the window. And `show_design_pane`
(#552) does switch the active room, by design (decided on #552). None creates
a thread, resolves one, or writes source.

| verb | route | kind |
| :-- | :-- | :-- |
| `list_design_harnesses` | `GET /api/design/harnesses` | read |
| `get_design_state` | `GET /api/design/state?harness=` | read |
| `open_design_entry` | `POST /api/design/entry` | write |
| `set_design_device` | `POST /api/design/device` | write |
| `show_element` | `POST /api/design/show` | write (transient) |
| `invoke_element` | `POST /api/design/invoke` | write (drives the prototype) |
| `show_changes` | `POST /api/design/changes` | write (transient) |
| `get_design_screenshot` | `POST /api/design/screenshot` | read (native capture) |
| `show_design_pane` | `POST /api/design/pane` | write (moves the user's view) |

- **`list_design_harnesses`** — `{harnesses: [{harnessId, name, entry,
  device, entries, mounted, ready}]}`. `entry` is `Harness.designEntry`,
  `device` is `Harness.designDevice` as stored (both `null` when unset;
  `get_design_state` likewise reports `entry: null` when unset),
  `entries` is what the toolbar picker lists. `mounted`/`ready` come from
  the webview and are `null` when no client is attached (no window) or it cannot
  answer within 3 s. This is the one design verb that answers with no
  client (see `no_client` below). A room
  with no design harness gets an empty list.
- **`get_design_state`** — the pane's live state plus `harnessId`:
  `entry`, `device`, `ready`, `loadFailed`, `errors[]`, `selected` (an
  element anchor or `null`), `scroll`. The pane must be mounted (open in
  Skein, not necessarily visible), otherwise it refuses `not_mounted`. A preview that has not
  loaded is not a refusal: it answers `ready: false` (and `loadFailed`).
  Timeout 5 s.
- **`open_design_entry`** `{harness?, entry}` — persists
  `Harness.designEntry`, as the toolbar picker does; works whether or not
  the pane is mounted. `entry` must be exactly one of the listed entries.
  Answers `{entry, previous, harnessId}`.
- **`set_design_device`** `{harness?, device}` — sets (an object) or
  clears (`null`: the pane fills, host pixel ratio, no touch)
  `Harness.designDevice`, as the toolbar does; works whether or not the
  pane is mounted. `device` is required (a missing key is
  `bad_arguments`, as is anything other than an object or `null`).
  Fields, validated by the frontend: `preset` (`none`, `custom`,
  `iphone-16-pro`, `iphone-14`, `android`, `ipad-air`), `width`/`height`
  (integers 100-4000, only with `custom`, both required there),
  `landscape` (boolean, not with `none`), `dpr` (0.5-4), `touch`
  (boolean: mouse drag as touch, plus `hover: none` / `pointer: coarse`
  emulation). Unknown keys are refused. Answers `{device, previous,
  harnessId}` (the normalized device now stored, and the one before).
  Timeout 10 s.
- **`show_element`** `{harness?, selector | anchor, reveal?}` — exactly one of a
  CSS `selector` or an `anchor` object (the #434 shape: `selector`,
  `tag`, `text`, `attrs`, `odId`, `source`; at least a `selector` or
  `tag` string is required, everything else is optional). `frame` (optional array of `<iframe>` CSS selectors from the top preview document down to the element's own document; absent = the top document) is carried on stored element anchors. Answers `{tier, highlighted, element, count?, score?,
  revealed?, harnessId}`. `tier`: `anchored`, `reanchored`, `selector` (a unique
  match) highlight the element. `stale` returns the best candidate in
  `element` but does **not** highlight it — never a guess. `ambiguous`
  means the selector matched `count` > 1 elements; nothing is
  highlighted. `not_found`: nothing highlighted; when the CSS selector does not parse
  the answer also carries `invalidSelector: true`. The pane must be
  mounted. `reveal` (boolean, default false; a non-boolean is
  `bad_arguments`) switches the room's active harness to this design pane,
  only when the user is already in this room; `revealed` is then present
  and says whether that happened. Timeout 10 s.
- **`invoke_element`** `{harness?, selector | anchor, action?, direction?,
  distance?, reveal?}` — taps or swipes one element of the page the pane previews,
  as the prototype's own page events (pointer and mouse events, then a
  click for a tap; a swipe is pointerdown, eight pointermoves, pointerup).
  It drives the **prototype, not Skein**: nothing in Skein changes, it
  creates **no thread** and no highlight, and it never takes focus or
  switches room or harness, except with `reveal: true` (see above). The target is exactly one of `selector` /
  `anchor`, same rules as `show_element`. `action` is `tap` (default) or
  `swipe`; a swipe requires `direction` (`left`, `right`, `up`, `down`)
  and takes an optional integer `distance` in CSS px, 8-2000, default
  120; `direction` and `distance` are refused with `tap`. A touch-mode
  device (`device.touch`) sends `pointerType: "touch"` events, otherwise
  `"mouse"`. A tap fires pointer and mouse press events at the element's
  centre and then `element.click()`; the click event itself carries no
  coordinates, and the tap is delivered to the element even if something
  covers it on screen. A swipe starts 4 px inside the edge of the element
  you target, so target the element that owns the gesture (for example the
  screen or frame container whose edge opens a drawer), not an inner
  child; prototypes typically measure the edge band against their own
  container. **Tiers, never a guess:** it acts only on a single, accepted
  match. `selector` (a unique match) and the anchor tiers `show_element`
  would highlight (`anchored`, `reanchored`) are acted on; `ambiguous`
  (`count` > 1), `stale` and `not_found` (with `invalidSelector: true`
  for an unparsable selector) invoke nothing. Answers `{tier, invoked,
  action, element, count?, invalidSelector?, domChanged?, visible, revealed?,
  harnessId}`; `visible` says the matched element had a non-zero rect when
  acted on (a tap still acts while hidden and reports `visible: false`; a
  swipe on a hidden pane refuses `not_visible`). `reveal` is as for
  `show_element`, and is what makes a swipe possible from a hidden pane;
  `domChanged` is present only when `invoked` and means something in the
  page changed within 300 ms (Skein's own overlay nodes excluded) —
  `false` suggests the prototype ignored the event. While the user is
  picking an element in that pane it acts on nothing and refuses `busy`.
  The pane must be mounted. Timeout 10 s.

- **`show_changes`** `{harness?, scope?, commit_sha?, reveal?}` — outlines,
  in the preview, the rendered elements whose JSX opening tag is on a line
  a diff scope changed. `scope` is `branch` (default), `pending` or
  `commit`, with the same meaning as `get_diff`; `commit` needs
  `commit_sha`, and `commit_sha` with any other scope is `bad_arguments`
  (as is an unknown scope or a non-boolean `reveal`, all before the
  guards). Skein works out each changed file's new-side lines: every added
  line, plus, for each run of deleted lines, the line after the run (or
  the one before it at the end of a hunk), so a deleted attribute line
  still touches its tag. A deleted file is sent as `deleted: true` with no
  lines; binary files are left out. At most 300 files and 20000 lines go
  to the page, beyond that the request is cut and the answer carries
  `truncated: true`. The page maps a line to an element only when it lies
  within a rendered element's JSX **opening tag** (its start line to the
  end line of the tag, so attribute lines count), all instances. **It
  cannot show** changes to logic, styles defined outside the tag, tokens,
  CSS, plain `.js`, closing tags, text, or elements not rendered right now:
  those come back as `unmapped`, and the answer's `limits` says so in
  words. It shows where changed lines render, not everything that looks
  different. Answers `{scope, commit_sha?, harnessId, highlighted,
  capped?, mapped: [{path, line, endLine, changedLines, elements,
  onScreen}], unmapped: [{path, lines?, reason}], noSourceInfo?,
  truncated?, revealed?, sitesCapped?, limits}`. `highlighted` counts
  outlined elements, including ones with no layout right now (`capped: true`
  when more than 200 matched and only the first 200 were outlined); the
  page scrolls to the first outlined element that has layout. Paths match
  case-insensitively. `sitesCapped: true` means the page stopped listing
  rendered sites at 5000, so a `file_not_rendered` entry may be wrong and
  the lists may be incomplete; `noSourceInfo: true` means the page reported no source sites
  at all (a build without source info). `unmapped` reasons: `deleted`
  (file deleted in this scope), `file_not_rendered` (no rendered element
  comes from the file) and `no_rendered_tag` (the file renders, but these
  lines are not in any rendered opening tag). The outline is transient
  (Escape or any click in the preview clears it, including an
  `invoke_element` tap), may coexist with `show_element`'s
  highlight, and creates no thread. **A scope with no changed files does
  not touch the pane** and answers `{scope, harnessId, files: 0,
  highlighted: 0, mapped: [], unmapped: [], note: "no changes in this
  scope"}`. `reveal` is as for `show_element`. The pane must be mounted
  and loaded. Timeout 10 s.

- **`get_design_screenshot`** `{harness?, maxEdge?}` (#552) — a PNG of what
  the design pane's preview iframe currently paints. The preview is
  cross-origin, so only the webview can read it: the frontend says where the
  preview sits (CSS px) and Rust captures that rectangle natively — WebView2
  DevTools `Page.captureScreenshot` with a clip on Windows, `WKWebView
  takeSnapshot` with a rect on macOS; Linux is unsupported. `maxEdge`
  (integer, default 1568 px, Claude's no-downscale long edge) is clamped to
  256-2576; the render scale is `min(devicePixelRatio, maxEdge / long edge)`.
  The MCP result is a text block (`harnessId`, `entry`, `width`, `height`,
  `scale`, `cssRect`) plus an `image/png` block; the HTTP mirror returns the
  same JSON with the image as base64 `png`. **It never shows the pane.** A
  pane that is not painted captures blank (verified on both platforms in the
  #552 spike: `display:none`, `visibility:hidden`, `opacity:0` and
  off-screen all come out blank, while a minimized, covered or
  off-screen *window* still captures), so it refuses `not_visible` with the
  reason: `other_room` (the user is in another room), `hidden_tab` (the
  design harness is not the one shown, or the frame or an ancestor is
  `visibility:hidden` / `opacity:0`), `not_laid_out` (no usable rect yet, or
  clipped by an ancestor, the splitter or the viewport to under 1px; the
  captured rect is the clipped one)
  or `no_pane` (not mounted). A PNG over 4 MiB is refused `too_large`; pass
  a smaller `maxEdge`. A missing window or a capture that takes over 5 s is
  `capture_failed`. Read-only towards the UI, but behind the same kill
  switch and `design_control` rate bucket as the other design verbs. Timeout
  5 s for the target lookup, 5 s for the capture.
- **`show_design_pane`** `{harness?}` (#552) — makes the pane visible by
  selecting its right-pane tab (or switching the docked/active harness), and
  switching the active room when the user is in another one. Answers
  `{shown, switchedRoom, revealed, reason?, harnessId}`; `revealed` is how:
  `already` (nothing moved), `show_docked`, `switch` or `room`; `shown:
  false` carries a `reason` when the pane did not become visible within the
  wait. Timeout 10 s. This is a **deliberate exception** to "never take
  focus", decided on #552, and the gate is the user's MCP client permission
  for this one tool (allow it, or set it to ask). That is why it is its own
  verb and not a flag on the screenshot. The intended loop: screenshot,
  `not_visible`, `show_design_pane`, screenshot again. The iframe may not
  have painted yet when `shown: true` returns: if the first screenshot after
  `show_design_pane` looks blank or unloaded, take it again.

Refusals (a code, then a reason):

| code | verbs | when |
| :-- | :-- | :-- |
| `archived` | all | the caller's room is archived |
| `no_design_harness` | `get_design_state`, `open_design_entry`, `set_design_device`, `show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`, `show_design_pane` | the room has no design harness |
| `harness_required` | same | several design harnesses and no `harness` (ids listed) |
| `not_found` (404) | same | `harness` is not a design harness of the caller's room — identical whether it exists in another room or not |
| `unknown_entry` | `open_design_entry` | `entry` is not a listed entry (first 20 listed) |
| `bad_arguments` | `show_element` | both or neither of `selector`/`anchor`, or an unusable one; `reveal` not a boolean |
| `bad_arguments` | `show_changes` | unknown `scope`; `commit` without `commit_sha`; `commit_sha` without `commit`; `reveal` not a boolean (before the guards, so no rate budget is spent) |
| `bad_arguments` | `invoke_element` | the `show_element` target rules; `action` not `tap`/`swipe`; `swipe` without `direction`, or an unknown one; `direction`/`distance` with `tap`; `distance` not an integer in 8-2000; `reveal` not a boolean (all checked before the guards, so no rate budget is spent) |
| `bad_arguments` | `set_design_device` | `device` missing or not an object/`null` (checked before the guards); an unknown key, bad preset or out-of-range value (reported by the webview) |
| `no_client` (403) | every design verb except `list_design_harnesses` | no client is attached to the daemon (#734): the verb needs the live pane, which only a client has (see below for what "attached" means). Checked after the argument checks, kill switch, rate cap and harness lookup, so those refuse first |
| `not_mounted` | `get_design_state`, `show_element`, `invoke_element`, `show_changes`, `show_design_pane` | reported by the webview: the pane is not mounted |
| `not_ready` | `show_element`, `invoke_element`, `show_changes` | reported by the webview: the preview has not loaded (`get_design_state` answers `ready: false` instead) |
| `not_visible` | `invoke_element` | reported by the webview, swipe only: the matched element has no layout. Usually the design pane is hidden: pass `reveal: true` (works when the user is in this room and no harness picker is open) or ask the user to show the design harness. It is also returned when the element itself is not rendered (zero size) on a visible pane. When `reveal: true` was passed but could not take effect (the user is in another room or has a harness picker open), the message says so instead of suggesting `reveal` |
| `not_visible` | `get_design_screenshot` | the pane is not painted (`other_room`, `hidden_tab`, `not_laid_out`, `no_pane`); call `show_design_pane`, then retry |
| `too_large` | `get_design_screenshot` | the PNG is over 4 MiB; pass a smaller `maxEdge` |
| `capture_failed` | `get_design_screenshot` | the capture timed out (5 s), or the window did not answer (409; with no window at all the verb refuses `no_client` first) |
| `busy` | `invoke_element` | reported by the webview: the user is picking an element in this design pane; try again once they finish |
| `disabled` | `open_design_entry`, `set_design_device`, `show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`, `show_design_pane` | the Design tools are off: `disabled: the Design tools are turned off in Skein's Settings` (the dispatcher refuses first, with its own wording; see "Tool groups") |
| `rate_limited` | `open_design_entry`, `set_design_device`, `show_element`, `invoke_element`, `show_changes`, `get_design_screenshot`, `show_design_pane` | more than 10 combined calls per calling room per minute (own bucket, `design_control`, separate from `open_harness`/`close_harness`); the guard runs before harness/entry validation, so refused attempts count against the budget |

"No client" means no client that declared the design capability can be
asked: the in-process seam reports itself not attached, and no socket
client announced `design` (#797). The Skein app reports attached while
it has at least one window, so with every window closed the design verbs
refuse `no_client`. Every capable client is asked and the first success
wins. A window that exists but times out or drops the
request is still a 409 (unavailable). Since #734 the
design verbs are the only agent verbs that ask a client, besides the
`files.dirty` question `close_room`/`close_harness` can put (see
above). The frontend request kinds are `design.panes`, `design.state`, `design.open_entry`,
`design.set_device`, `design.show_element`, `design.invoke_element` (see `agent_api/verbs/design.rs`) and
`design.show_changes` (`{roomId, harnessId, scope, files: [{path, lines, deleted}],
truncated?, reveal?}`, see `agent_api/verbs/design_changes.rs`),
`design.capture_target` and `design.show_pane` (`{roomId, harnessId}`, see
`agent_api/verbs/design_screenshot.rs`).

## Finding rooms by path (#354, epic #266 slice A)

`find_rooms_for_path` is the first verb in this API whose answer is
**not** scoped to the calling room — read the scope note below before
relying on it from anywhere that assumed every verb was room-local.

### `find_rooms_for_path`

`{ path }` — every room, open or archived, whose worktree touches
`path`. HTTP mirror: `GET /api/rooms/find?path=<p>`, same bearer token
as every other route. This verb refuses an argument or query parameter it
does not know (HTTP 400), so that a misspelt `daemon` is never answered about
this machine.

```json
{
  "rooms": [
    {
      "room_id": "…",
      "name": "…",
      "cwd": "…",
      "repo_root": "…",
      "branch": "…",
      "archived": false,
      "safe_to_remove": false,
      "retired": false,
      "repo_mismatch": false,
      "match": "cwd"
    }
  ],
  "unreadable_rooms": 0
}
```

- `match` is `"cwd"` when `path` normalises to exactly the room's
  `cwd`; `"inside_room"` when `path` is a path-segment-boundary
  descendant of the room's `cwd` (checking a file inside a worktree);
  or `"contains_room"` when the room's `cwd` is a path-segment-boundary
  descendant of `path` (checking a `<repo>-wt` parent that holds
  several worktrees) — the direction matters for a folder-removal
  decision, so it is never a bare "one contains the other". Exact
  matches sort first.
- `repo_root` is `null` for a room outside any git checkout.
- `safe_to_remove` is `false` for every **open** room — an open room
  means don't touch this folder, full stop — and `true` only for an
  **archived** one. This verb only reads: it does not itself archive or
  remove anything, whatever `safe_to_remove` says. `archive_room`,
  `remove_worktree` and `delete_room` stay refused by name; `close_room`
  (#411) is a real verb now, but a separate, guarded one — see "Closing
  a room, and controlling harnesses" above.
- `retired` is `true` for a room the user retired (#417): archived
  history that open-from-outside never matches. It is reported here only
  so a sweep can see it, and is always `safe_to_remove`.
- `repo_mismatch` is `true` when the room recorded a repository identity
  (#418, its root commits) and its folder now holds a different
  repository, none, or an empty one (no commits yet); only a shallow
  clone is left unjudged. Such a room is skipped by open-from-outside until
  the user resolves it; `safe_to_remove` is unaffected.
- Path comparison uses the same normalisation room grouping already
  relies on (`app/src/roomGroups.ts`'s `normalizePath`): backslashes to
  forward slashes, one trailing separator stripped, case-folded, on
  every platform, and matched on path-segment boundaries so `foo` never
  matches `foobar`. An empty `path` is refused as an invalid argument.
- Reads Skein's persisted room table, which the daemon's room store
  rewrites on every room change including archive, so the answer reflects
  live open/archived state for as long as skeind keeps running.
- `unreadable_rooms` counts rooms Skein holds but could not read as
  this response was built — a persisted row that failed to parse, or
  one already parked in quarantine (#167) — and so could not be
  checked against `path` at all. It is non-zero only when Skein's own
  room table has damage; a healthy install always reports 0. When it
  is non-zero, `rooms` may be missing an entry: do not read a path's
  absence from `rooms` as permission to remove that folder.

**Asking a linked daemon (#1113).** `{ path, daemon? }`. Without `daemon`, or
with this daemon's own id, the answer is about this machine only. A linked
daemon is never asked unless it is named. With its id as `daemon`, only that
daemon is asked, live, about `path` on its disk:

- Its rooms have a qualified `room_id`, `daemon` and a `url`. The reply also
  has `daemon` at the top, and `has_more`: true means rooms may be missing from
  `rooms`.
- `safe_to_remove` is `true` only when that daemon says so and the room is
  archived or retired.
- When it cannot answer, the call is refused (see "Listings across linked
  daemons" for the codes). The answer is never an empty list, and the cache is
  never used. **No answer is not permission to remove a folder.** Treat the
  folder as in use.
- An empty `rooms` with `has_more: true` or a non-zero `unreadable_rooms` is
  not permission either.
- A blank path, or one over 4096 bytes, is not accepted.

### Scope note

`find_rooms_for_path` deliberately reaches beyond the calling token's room
(see Identity, above, for the others that do), settled on epic #266 by
#275: the bearer token guards against a replay from a
leaked log, not against the user's own agents, and a single director
room spanning several projects is a wanted shape, not a hole to close.
The rest of #266 slice A — `list_rooms` / `get_room`, #356 — reuses
this same rule, so this note will end up describing three verbs, not
one.

Consumer: the `worktree-sweep` skill's "which rooms own this folder"
check is switching to this verb (#357).

## Room and harness links (#812)

`create_room`, `list_rooms`, `get_room` and `list_harnesses` hand out
a clickable link for every room and harness, in the field `url`
(`create_room` also returns `harnessUrl`). The scheme is the running
build's own deep-link scheme (`skein`, `skein-dev` or `skein-local`),
so a link from a dev build opens the dev build. skeind is told it at
start (#1093), with `--link-scheme` or `SKEIND_LINK_SCHEME`: the app
passes its own build's scheme, and the host package's units set the
variable to `skein` (skeind-host.md). Told neither, skeind returns no
`url`.

- room: `<scheme>://room/<roomId>?daemon=<daemonId>`
- harness: `<scheme>://room/<roomId>?daemon=<daemonId>&harness=<harnessId>`

Ids are percent-encoded. A daemon with no configured scheme omits the
field rather than guessing one.

**Print the `url` verbatim; never build one.** The shape is Skein's to
change, and only Skein knows which scheme this build answers to.

A click on the link in a harness terminal focuses the room, and with
`?harness=` that harness too. An archived room is reopened first; an
id Skein does not know shows a toast and changes nothing. Known gap: on
Windows and Linux, while the CLI has mouse tracking on, the click goes to
the CLI and not to Skein's link handler.

Renders the flow below; the text is authoritative, the diagram is not
normative.

```mermaid
flowchart TD
    A["Agent prints the url"] --> B["Click in the harness terminal (xterm link handler)"]
    B --> C["plugin-opener hands the url to the OS"]
    C --> D["OS scheme handler starts or finds Skein"]
    D --> E["single-instance + deep-link forward it to the running Skein"]
    E --> F["open_request.rs: parse, pending slot, poke"]
    F --> G["Frontend open_request_take"]
    G --> H["Jump: unarchive, switch room, select harness"]
```

## Listing rooms and harnesses (#356, epic #266 slice A)

Three more read-only verbs, cross-room for the same reason
`find_rooms_for_path` is: a director that opened several rooms with
`create_room` needs to see them, and no single room's token could
scope that question. `list_rooms` alone takes a room-scoped filter,
`created_by: "me"`, checked against the *caller's* room rather than
widening what the token can see.

Every phase these three verbs report (`lifecycle` on `list_rooms`,
`phase` on `get_room` and `list_harnesses`) is read fresh on every
call from the daemon's own phase machine (#732), with no round trip to
the webview. Anything the daemon cannot vouch for — a harness it has
no record of, or an archived room — reads `"unknown"`, never a guess and never
`"idle"`: that is a real phase, and reporting it without an answer
would be a lie Skein never told itself.

### `list_rooms`

`{ created_by?, include_archived?, include_retired?, lifecycle?, limit?,
since?, fields? }` — Skein rooms across every project, newest first,
paged. **Archived rooms are hidden by default**: pass
`include_archived: true` to see them (to check that a room landed and
was archived after your own context is compacted), and
`include_retired: true` for retired rooms (archived rooms marked as
history) too. The default is not the full set. Any `created_by` value
other than `"me"` is refused rather than silently ignored, since a typo
here would otherwise read as "show me everything" and a director would
never notice its filter never applied.

All arguments are optional:

- `created_by` — `"me"` only: rooms this room opened with `create_room`.
- `include_archived` (boolean, default `false`) — archived rooms are
  hidden by default; `true` includes them, but not retired ones.
- `include_retired` (boolean, default `false`) — retired rooms appear
  only with this; `true` also includes the other archived rooms.
- `lifecycle` (array; `spawning`, `running`, `idle`, `waiting`,
  `permission`, `exited`, `archived`, `unknown`) — keep only rooms with
  these lifecycles; unknown values are refused. Applied after the
  archived/retired visibility, so `"archived"` matches nothing unless
  `include_archived` or `include_retired` is set.
- `limit` (integer, default 50, max 500; `0` means the default).
- `since` (string) — a `room_id` from a previous page; returns the
  rooms after it (exclusive). Refused if it names no room in the
  visible list (after archived/retired visibility, before `lifecycle`,
  so a cursor room whose lifecycle changed still works).
- `fields` (`"full"` | `"summary"`, default `"full"`) — `"summary"`
  omits `cwd`, `repo_root`, `created_by`, `lead_harness_id`, `base_sha`
  and `prompt_first_line`.

Order is stable, newest first: open rooms first (most recently created
first), then archived rooms by most recently archived; ties by room id.
The order is by lifecycle block, so a room archived (or reopened)
mid-paging moves blocks and may be skipped or seen twice, and a cursor
naming a room that has since become hidden (e.g. archived without
`include_archived`) is refused: start again without `since`.
Over HTTP, `GET /api/rooms` takes the same names as query parameters,
with `lifecycle` comma-separated (`lifecycle=running,waiting`).

**Changed in #612.** Archived rooms used to be always included and
unpaged. Callers that relied on seeing archived rooms must now pass
`include_archived: true` (and `include_retired: true` for retired ones),
and page with `since` when `has_more` is true.

Each room reports `room_id`, `url` (a clickable link to the room, see
"Room and harness links"; absent when skeind was given no link
scheme), `name`, `cwd`, `repo_root`, `branch`,
`archived`, `retired`, `harness_count`, `created_by`
(`{ room_id, harness_id }`, present only for a room `create_room` opened), `base_sha` and
`prompt_first_line` (both recorded at create time by `create_room`,
so absent on a room from before #330 or one the user opened by hand),
`lead_harness_id` (the harness `send_message` would actually reach if
addressed to this room id — absent when nothing in the room can read
mail), `lifecycle` (`"archived"`, a live phase, or `"unknown"`), and
`last_status` — the first line and timestamp of the **last message
that room sent the caller**, absent if it never has. `last_status`
alone is enough for a director to rebuild its table without replaying
any mail.

`unreadable_rooms` counts persisted rooms Skein holds but could not
parse (the same count `find_rooms_for_path` reports) — non-zero only
when Skein's own room table has damage, and a sign that `rooms` may be
short. `has_more` is true when another page exists; page again with
`since` = the last returned `room_id`.

### `get_room`

`{ room }` — one open room by id, created by anyone, not
only rooms the caller opened. An id nobody recognises, or one that
resolves to an archived room, is refused loudly and by name — never a
bare empty result, since #356's whole point is a director inspecting a
room it does not own.

Reports the same room fields as `list_rooms` (including `url`; minus
`archived`, `retired`, `harness_count`, `lead_harness_id`, `lifecycle` and
`last_status`), plus `harnesses` — each
with `harness_id`, `url` (its link), `name`, `kind`, `agent`, `session_id` and its live
`phase`, `outstanding_subagents` and `outstanding_background_tasks`
(#448, below) — and a `signoff` block: the **same sign-off `review_status`
returns**, produced by the same function, so `get_room` can never
report a different answer than that room would give about itself. That
includes `required`, resolved for the room being read.
`signoff_unavailable` (with `signoff` then absent) explains why there
is none: the room has no worktree, or it is on a linked daemon.

There is no `review_status { room }` alias: `get_room` is the one
read path for another local room's sign-off.

**Outstanding work (#448).** `outstanding_subagents` and
`outstanding_background_tasks` (on `list_harnesses` entries too) are
the counts behind a harness that reads `running` while Skein's UI says
"delegating" or "background": subagents still working, and background
tasks running and not overdue — exactly what the end-of-turn deferral
counts, nothing more. They let a planner tell "waiting on a task" from
"waiting on you": a `running` harness with a non-zero count is
waiting on its own delegated work, not on anyone's input. Both are
always present and are `null` when Skein cannot say — the daemon has
no record of the harness — never `0` as a guess. They come from the
same read of the daemon's phase machine as `phase`, so they are as
fresh as it is.

### `list_harnesses`

`{ room? }` — every harness in every open room, or, with `room` given,
every harness in that one room, refused loudly by name if it does not
exist or is archived. Archived rooms are otherwise skipped entirely
when `room` is omitted: none of their harnesses have a live process to
ask a phase of. Each entry names its `room_id`/`room_name` alongside
the same per-harness fields `get_room` reports, including `url`, the
link to that harness (see "Room and harness links").

### Listings across linked daemons (#1113)

`list_rooms`, `get_room` and `list_harnesses` reach the daemons this one is
linked with (see [remote-mode.md](remote-mode.md)), in either direction. With
no linked daemon nothing changes: the replies are the same and have no
`daemons`. How a merged list is built is drawn in
[skeind-p3b-design.md](skeind-p3b-design.md), Figure 7.

**Ids and entries.** A foreign `room_id`, `harness_id` or `lead_harness_id` is
`<daemonId>/<id>`; local ids stay bare. A foreign room or harness also has
`daemon: { id, host_name }` (not the `harnesses[]` inside `get_room`) and a
`url` that carries that daemon's id.
`host_name` is the name this machine stores for the link. `created_by` is bare
when the creator is on this machine and qualified when it is not. There is no
`session_id` or sign-off for a foreign entry.

`list_rooms` gives `last_status` for a foreign room too, `live` or `stale`. It
is read from this machine's own mailbox and never asked from the other daemon.
Its `created_ms` is when this machine stored the message.

**`daemons`.** One entry per linked daemon: `daemon_id`, `host_name`, `state`,
and when they apply `as_of_ms`, `has_more`, `unreadable_rooms` and `reason`.

| `state` | Meaning |
| :-- | :-- |
| `live` | It answered this call, or it was not asked and the link is up |
| `stale` | What is known of it comes from the cache, as of `as_of_ms` |
| `offline` | No answer, and nothing of it is shown |

| `reason` | Meaning |
| :-- | :-- |
| `daemon_offline` | It cannot be reached, or the link is paused |
| `daemon_incompatible` | It runs a version this one cannot talk to |
| `outcome_unknown` | No answer within 3 s, or the link failed after the request was sent |
| `peer_cap` | Too many listing requests; try again in a minute |
| `listing_disabled` | Its Directory tool group is off |
| `internal` | It failed to answer |
| `bad_reply` | Its answer could not be read |
| `refused` | It refused for another reason |

A `live` entry has no `reason`. No text from the other daemon is shown.

**`list_rooms`.** Local rooms come first, then each linked daemon's. All the
daemons are asked at the same time, with a 3 s deadline each.

- A daemon that does not answer shows its cached rooms, each with
  `stale: true`. The cache is refreshed every 60 s, so a room created just
  before the daemon went offline can be missing. A cached room has no `cwd`,
  `harness_count`, `lead_harness_id`, `base_sha` or `prompt_first_line`, and
  its `lifecycle` is `archived` or `unknown`.
- With `listing_disabled` none of its rooms are shown, cached ones included,
  and it is `offline`. Any call that gets that answer also has the cache
  deleted.
- The filters and `limit` apply to each daemon on its own.
- The top-level `has_more` is about local rooms only. Each daemon has its own
  in `daemons`.
- `since` as a bare id, or with this daemon's own id in front, pages local
  rooms only. `since` as `<daemonId>/<id>` pages that daemon only, and the
  top-level `has_more` is `false`. A daemon whose rooms a page leaves out is
  not asked, and its entry has no `has_more`.
- `created_by: "me"` finds the rooms this room created, on this daemon and on
  linked ones. It compares the daemon id and the room id together. No room can
  be created on a linked daemon yet (#1114).
- A room whose id has a hand-made form is left out, and that daemon's
  `has_more` is `true`. `has_more` can also stay `true` on the last page, when
  the daemon left out rows over its cap.

**`get_room`** with `<daemonId>/<id>` asks that daemon, live only. The reply
has `daemon`. `signoff` is absent and `signoff_unavailable` says that a sign-off is not
shared between linked daemons.

**`list_harnesses`** with no `room` lists the local harnesses, then those of
every linked daemon, live only. A daemon that does not answer adds none and is
`offline` in `daemons`. A daemon's `has_more` says that harnesses of it were
left out. With `<daemonId>/<id>` it lists that room only,
`daemons` has that one entry, and no answer is a refusal. A bare `room` gives
the reply for local rooms.

**Refusals.** `get_room`, `list_harnesses` with a foreign `room`,
`find_rooms_for_path` with `daemon` and a foreign `since` are refused with
`<code>: <words>`:

- `unknown_daemon`: this daemon has no link to it.
- `invalid_id`: the id does not have the right form.
- `not_found`: no such room there. `archived`: the room is archived.
- `invalid_path`: the other daemon does not accept the path.
- The `reason` codes above, when there is no answer to use.
- A foreign `since` with neither a usable answer nor a cache is refused with
  that daemon's `reason` code (`listing_disabled` ignores the cache), and like
  a local one when its id is not in the listing.

**Limits.** One reply carries at most 500 rows and 1 MiB. A daemon answers 30
listing requests in 60 s from one linked daemon. Every agent listing that asks
it counts, and so does the refresh. Strings from a linked daemon are cleaned
and cut: names, kinds and agents to 64 characters, branch and
`prompt_first_line` to 200, paths to 1024. `get_room` drops harnesses past
the reply limits with no marker.

### `context_status`

No arguments (`GET /api/context`). Returns `{ harness_id,
context_tokens, limit, agent, limit_source, matched_pattern, over_limit }`
for the **calling** harness only:
`context_tokens` is the latest turn's context size (`harness_log::
context_sizes`), `null` when the harness has no `turn_cost` row yet or
its kind reports none (Hermes); `limit` is the limit that applies to
this harness: the first per-agent rule in Settings (`contextLimits`)
whose pattern matches the harness's agent, else the global
`contextThreshold`; `null` when neither is set. `agent` is the
harness's agent, `null` when it has none. `limit_source` is `"pattern"`
when a rule set the limit and `"default"` otherwise, and
`matched_pattern` is that rule's glob (`null` for `"default"`).
`over_limit` is true only when both are present and
`context_tokens >= limit`. Unlike the rest of the
directory group it is not cross-room: it needs `X-Skein-Harness`
(refused, 403, without it), and a harness id that is not in the token's
own room is a 404, so the verb cannot be used to read another harness's
size. It sends nothing and nudges nothing; the agent decides what to do.
The separate nudge Skein pastes when the limit is crossed is described
in [context-limit-nudge.md](context-limit-nudge.md).

### Scope note

`list_rooms`, `get_room` and `list_harnesses` all read across every
room the same way `find_rooms_for_path` does — see the scope note
under "Finding rooms by path" above, which this reuses rather than
restating. `list_rooms`'s `created_by: "me"` is a filter on the
result, not a narrowing of the token's own reach: an unfiltered call
still lists every room on the machine.

Still refused for every room these three can see, the same as
everywhere else in this API: `resolve`, `approve`/`sign_off`/
`mark_approved`, and `archive_room`/`remove_worktree`/`delete_room`.
`close_room` (#411) is a real verb elsewhere in this API, but reading a
room through `list_rooms`/`get_room`/`list_harnesses` proves nothing
about whether closing or adding to it would succeed — that runs its
own creator/scope/sign-off checks when `close_room`/`open_harness`/
`close_harness` are actually called. A director can watch a gate; these
three never open or close one themselves, on its own room or anyone
else's.

Out of scope for #356: a room's message history — now `message_history`
above (#364) — and notifying a director when a child room's sign-off
changes; these verbs are pull, not push.

## The permission-required signal (#86)

`POST /api/harness/permission` is not an agent verb — it carries no MCP
tool, and no agent ever calls it on purpose. It exists so "permission
required" can be a first-class activity phase instead of folding into
end-of-turn `waiting`.

The caller is the `PermissionRequest` command hook Skein's Claude Code
plugin injects (#215): the hook fires only when a permission dialog is
actually shown, POSTs its own JSON payload to this route, and always
exits 0 so a curl failure never fails the tool call it is reporting on.
opencode has no hook mechanism to match; its harness derives the same
phase straight from the `permission.asked` / `question.asked` events on
its own `/event` stream, and never calls this route at all.

Same two headers as every other route — `Authorization: Bearer` and
`X-Skein-Harness` — but here `X-Skein-Harness` is not mere attribution:
the harness id **is** what the event is about, so it must be present
*and* name a harness the room actually contains, or the answer is `400`
rather than a silent no-op.

The body is read leniently: only `tool_name`, `agent_type` and
`agent_id` are pulled out of it (all optional), and a body that is not
JSON at all still answers `204` — the hook's payload shape belongs to
Claude Code, not to Skein, and a future shape change must not start
breaking the harness's turn. `tool_input` is never read or logged; a
permission dialog is often asking about the very thing that would be a
secret. `agent_id` is present only when the hook fires inside a
subagent — it is what lets Skein tell whose dialog is open, so one
subagent's tool result can't clear another's (#276, epic #298).

A successful call emits `skein://harness-permission` —
`{ roomId, harnessId, toolName: string | null, agentType: string | null, agentId: string | null }`
— and answers `204 No Content`. The route also writes one
`tracing::info!` per request (#176).

## The launch signal (#273)

`POST /api/harness/session-start` is not an agent verb either. A
freshly spawned Claude harness has no JSONL transcript at all until the
first prompt, and the transcript tail is the phase store's
authoritative source everywhere else — so a harness sat there before
its first prompt never left `spawning`. This route gives it a way out.

The caller is the `SessionStart` command hook Skein's Claude Code
plugin injects (#215): it fires on every session start, resume, clear,
compact and fork, with no matcher restricting it to only the first.
That is deliberate rather than an oversight — the frontend only ever
acts on a harness still in `spawning`, so a later fire (a `clear` or a
`compact` mid-session) is a free no-op. opencode has no hook mechanism
to match; it already reports liveness over its own `/event` SSE stream
and never calls this route.

Same two headers as the permission route, and `X-Skein-Harness` is
authoritative the same way: absent or unknown is `400`, not a silent
no-op.

The body is Claude Code's own hook payload — it also carries
`session_id`, `cwd`, `transcript_path`, `permission_mode` and sometimes
`model` — and none of it is Skein's to police. Only `session_id` and
`source` are read (forwarded to the frontend, and `source` logged), and
a body that is not JSON at all still answers `204`: a future payload
shape change must not start breaking a harness's launch.

The frontend uses them to follow a conversation: `clear`, `resume` and
`fork` re-point the harness at the reported id at once (#116). A
`startup` carrying a different id from the bound one is adopted only
when its transcript exists on disk while the bound one's does not
(#539 — Claude can start under a second id and write everything there);
if the bound transcript exists, the ping is the #78455 phantom or a
nested child and is dropped.

Duplicate fires must stay harmless, and not only because of the
matcher-less hook above: upstream anthropics/claude-code#78455 reports
`SessionStart` firing twice within a few hundred ms for the same
project, once for a "phantom" session that never materialises, with a
payload indistinguishable from the real one. Nothing here or downstream
may hang a consume-once side effect on this route — emitting the event
twice is fine.

A successful call emits `skein://harness-session-start` —
`{ roomId, harnessId, sessionId, source }` (the last two nullable) — and
answers `204 No Content`.

### Hermes hook routes (#625)

Hermes harnesses report through shell hooks (`skein-hook.py`/`.sh` in the
injected profile), authenticated like Claude's hooks (Bearer room token
plus a valid `X-Skein-Harness`, else 401/400). Three URLs receive them:
`pre_approval_request` and `post_approval_response` post to
`/api/harness/permission`, `on_session_start` to
`/api/harness/session-start`, and everything else (`pre_llm_call`,
`pre_tool_call`, `on_session_end`, `subagent_start`, `subagent_stop`,
`on_session_finalize`, ...) to `POST /api/harness/hermes-turn`.

A body is Hermes' when its top-level `hook_event_name` is a string
starting with a lowercase letter (`pre_llm_call`; Claude's names are
`PascalCase`). On the two shared URLs a Hermes body emits ONLY
`skein://harness-hermes-hook`, never the Claude-shaped event; any other
body keeps the Claude behaviour unchanged. On `hermes-turn` a non-Hermes
body answers `204` and emits nothing. Unparseable bodies always answer
`204`.

The event payload (camelCase, absent values `null`): `roomId`,
`harnessId`, `event` (the raw hook name), `sessionId`, `turnId`,
`toolCallId`, `toolName`, `platform`, `surface`, `description`,
`choice`, `completed`, `interrupted`, `failed`, `turnExitReason`,
`model`, `childSessionId`. `sessionId`/`childSessionId` pass the same
id check as Claude's (else `null`); `description` is capped at 500
characters and every other string at 128. `tool_input`, prompts and
conversation history are never read or forwarded, and the one
`tracing::info!` per request logs only event, harness, session, turn
and surface.

The three routes accept bodies up to 64 MiB (the rest of the API keeps
1 MiB): the `.sh` hook posts `pre_llm_call` raw, and it carries the whole
conversation history.

Every approval produces two `pre_approval_request`s. The first has
`surface: "smart"` (Hermes' own LLM pre-check): no dialog is shown and
no `post_approval_response` follows, so a consumer must not treat it as
a permission wait. The second (`cli`/`gateway`) is the real dialog and
is answered by `post_approval_response`, paired by `toolCallId`.

Hermes' `on_session_end` fires at the end of every TURN, not of the
session, so it has nothing to do with `/api/harness/session-end` (#318),
which is Claude's `SessionEnd`. The real end of a Hermes session is
`on_session_finalize`, delivered on `hermes-turn`.

### The session-end signal (#318)

`POST /api/harness/session-end` mirrors the route above, fed by the
plugin's async `SessionEnd` hook. In a Claude harness's post-exit shell
(where the plugin loads via `CLAUDE_CODE_PLUGIN_DIRS`), Skein binds the
pane to the first claude that starts there and releases it when that
claude's session ends. Same headers and `400`/`204` rules. It reads
`session_id` (validated like session-start's) and `reason` (at most 32
characters) and emits `skein://harness-session-end` —
`{ roomId, harnessId, sessionId: string | null, reason: string | null }`.
The permission event likewise gained `sessionId: string | null`.

#### Nested claude via the PowerShell tool (#521)

The Bash tool is covered by the `CLAUDE_ENV_FILE` unset; the PowerShell
tool does not source `CLAUDE_ENV_FILE` (upstream
anthropics/claude-code#60697, closed not planned), so a nested `claude`
started there loads the plugin. Probed on Claude Code 2.1.288 (Windows):
the outer and nested hook environments differ only in per-session values
(`CLAUDECODE` and `CLAUDE_CODE_CHILD_SESSION` are 1 in both), and a
PreToolUse `updatedInput` prefix that clears the variable is refused by
the PowerShell tool's own env-mutation check, so there is no environment
guard. The frontend gate makes the posts change nothing: `startup` is
ignored while the claimed claude is busy; `resume`/`clear`/`fork` with a
different id are ignored while its main session is mid-turn (outstanding
background work alone does not count); permission pings are dropped unless
the session id matches the claim; SessionEnd for another id is ignored.
Residual: a nested claude started from a background subagent's PowerShell
call while the main session sits at its prompt looks like the user's own
`resume`/`fork` and moves the claim. The posts are still received and logged (one `tracing::info!`
each), and the nested claude also has Skein's MCP review/mail tools
loaded under the harness's room token (the token is in the shell env
regardless).

## The plan-usage report (#900)

`POST /api/harness/plan-usage` is not an agent verb either. It is how a
Claude harness tells Skein how much of the subscription's limit windows
is used. The caller is the status line wrapper Skein injects with
`--settings` (`skein-statusline.sh`), not Claude Code itself and not the
agent.

The bearer token (`Authorization: Bearer <room token>`) is required.
`X-Skein-Harness` is attribution only and need not name a harness of the
room (the permission route answers 400 for that; this one does not). Any
holder of a room token, including an agent in that room, can post a
report, and the latest report wins account-wide; this is accepted because
the figure is display only. The body is Claude Code's whole
status line JSON; only `rate_limits` is read. Once authenticated the
route always answers `204 No Content`: a body without `rate_limits`, or
one that is not JSON, changes nothing. The body is never logged, because
the status line carries paths and the session's working directory.

The daemon keeps the latest report from any Claude harness, since usage
belongs to the account, and emits `skein://plan-usage` when the windows
change or every 60 s. `plan_usage_snapshot` reads the latest report back.
How it is injected, what is shown and its limits: [plan-usage.md](plan-usage.md).

## What it will not do

There is no `resolve` and no `approve`, and there never will be here.
An agent that can close its own comments removes the only gate in the
loop; one that can sign off its own work removes it a level higher. In
both cases the reviewer would find their approval on code they never
read.

Each is refused three ways, on purpose:

- absent from `tools/list`;
- refused **by name** in `tools/call` — `resolve`, `resolve_thread`,
  `close_thread`, `mark_resolved`, and `approve`, `sign_off`,
  `mark_approved` and friends all come back with a reason. A model told
  a tool is merely *missing* goes looking for another way in; a model
  told *whose decision it is* stops.
- `POST /api/comments/{id}/resolve` and `POST /api/status` exist and
  answer `403`, so the answer reads as design rather than as "not
  implemented yet".

Likewise, an agent cannot answer a permission dialog, its own or
another's. The dialogs of a structured harness (#937) are answered only
through the daemon's `structured` requests, which are not agent verbs;
see [structured-mode.md](structured-mode.md).

Nor can an agent change whether a sign-off is required: no agent verb
writes that setting.

Nor can an agent trust a folder for a structured session (#1120).
Trusting a folder lets its hooks, environment settings and MCP servers
run, so the user answers it in the structured view of the harness.
Seeing and removing the trusted folders is the user's too (#1134).
`trust_folder`, `accept_folder_trust`, `folder_trust_accept`, `grant_folder_trust`,
`set_folder_trust`, `answer_folder_trust`, `list_trusted_folders`,
`trusted_folders`, `remove_trusted_folder`, `revoke_folder_trust` and
`untrust_folder` are refused **by name** in `tools/call`.

**Creating a room is allowed; only the room that opened it may close
it, and only once it is done.** `create_room` (#330) was deliberately
not paired with any `close_room` at first — the line it drew was
*whose decision it is*. #411 narrows that line rather than erasing it:
in Skein, closing a room **is** archiving it, and archiving is
reversible — the worktree, the branch and the room record all stay,
and the user can reopen it from the archived-rooms list any time — so
the decision `close_room` actually makes is smaller than tearing
anything down. It is still guarded hard: only the room named in the
target's `createdBy` may call it, never a room closing itself, and only
once that room's own reviewer sign-off is approved for its current
HEAD — the one fact Skein already owns about whether the work is done.
Where the user has turned the requirement off for that room's project,
this last condition does not apply. `open_harness`/`close_harness`
extend the same *whose decision* line one level down: a room may add or
stop a harness in itself or in a room it created, never in any other
room, and never the harness making the call. See "Closing a room, and
controlling harnesses" above for all three.

`archive_room` stays refused **by name** in `tools/call`, the same
three-way treatment as `resolve`/`approve` above, but now points the
caller at `close_room` instead of at "no" — there is one verb with one
set of rules, not two names for the same refusal. `remove_worktree`
and `delete_room` stay refused by name outright: destroying stays the
user's decision, and #411 does not carve out an exception there —
Skein still performs no git mutations of its own (`CLAUDE.md`).

## Errors

Loud, and distinguishable (#176):

| status | meaning |
| :-- | :-- |
| `400` | malformed JSON, an `MCP-Protocol-Version` we do not speak, an unknown history `direction` on `/api`, or (on the permission and session-start routes only) a missing/unknown `X-Skein-Harness` |
| `401` | no bearer token, or one that was never minted |
| `403` | a revoked token — including the token of a room that was archived or removed, which is revoked with it (#734) — a non-localhost `Origin`, `resolve` / `approve`, or any verb refusal on `/api` (such as a design verb's `no_client`) |
| `404` | the token's room is gone, with its token still active, or `not_found` / `unknown_daemon` on `/api` |
| `405` | `GET`/`DELETE /mcp` — no stream, no sessions |
| `409` | on `/api`, not available: for example the room has no folder to diff, or git could not answer |
| `500` | on `/api`, an internal error |
| `410` | the token is still active but its room is archived. The room-store observer revokes the token when the room is archived, so a caller normally sees `403` first; `410` is what is left for an archive the observer has not yet processed |

A *tool* that ran and refused is different: it comes back inside a
successful JSON-RPC result with `isError: true` and the reason as text.
A protocol-level error is handled by the client's plumbing and never
reaches the model, which would then simply try again.

Non-localhost `Origin` is rejected because a page in the user's browser
can otherwise reach 127.0.0.1 by DNS rebinding — the MCP spec requires
the check, and the listener binds 127.0.0.1 only besides.

## How it reaches the harness

Nothing to configure: #215 wires this at spawn. Skein ships a small
config bundle as an app resource and points each CLI at it for that
session only.

| harness | what Skein does |
| :-- | :-- |
| Claude Code | appends `--plugin-dir <resources>/harness-config/claude-plugin` |
| opencode | sets `OPENCODE_CONFIG=<resources>/harness-config/opencode/opencode.json`; a v2 spawn (the serve sidecar and its TUI) gets `opencode.v2.json` instead, which differs only in the v2-native `mcp.servers` shape and `codemode: false`, since v2 otherwise offers MCP tools only inside its `execute` tool (#695) |
| Hermes | runs in Skein's own profile `skein`, whose `config.yaml` carries the `skein` MCP entry (#626) |

The bundle's configs interpolate the variables above — `${VAR}` for
Claude Code, `{env:VAR}` for opencode — so the ephemeral port still
never has to be agreed in advance.

**Nothing is written into the worktree.** No `.mcp.json` to exclude
from the review's own diff, no MCP trust prompt on first run, and
nothing left pointing at a dead port once the room is archived.

**Both mechanisms are additive.** `--plugin-dir` loads alongside the
plugins and connectors you installed (it shadows only a plugin of the
same name); `OPENCODE_CONFIG` is *merged* between your global config
and the project's, so your providers and credentials survive and a
repo's own `opencode.json` still wins. **Settings →
Environment** shows exactly what is injected and can switch either off
— turning the opencode one off is how you reclaim `OPENCODE_CONFIG`
for a config file of your own. The shell Skein leaves behind after
opencode exits gets `OPENCODE_CONFIG` as well, so an `opencode` typed
there sees the review tools too.

The Claude Code plugin also carries a `skein-review` skill describing
the review loop, and a `skein-mail` skill covering the mailbox and
`create_room`. Skills are loaded lazily, so neither costs anything
until used.

Inside a Claude Code harness, `/mcp` should list the server and
`review_status` should answer. The tools are named
`mcp__plugin_skein_api__<verb>` — plugin-provided MCP servers carry
a `plugin_<plugin>_<server>` prefix. opencode names them
`skein_<verb>`. An agent's own `tools` allowlist (#246/#247) that still
names the old `mcp__plugin_skein_review__…` / `skein-review_…` tools
must be updated to the new names, or it silently hides the whole
server.

**By hand, from inside a harness** — useful for checking the server is
actually up:

```bash
curl -s "${SKEIN_REVIEW_URL%/mcp}/api/health"
curl -s -H "Authorization: Bearer $SKEIN_REVIEW_TOKEN" \
        "${SKEIN_REVIEW_URL%/mcp}/api/comments"
```

Settings → About shows the bound port, or says why there is none.

### Hermes (#626, #627)

Hermes reads MCP servers only from a profile's `config.yaml` — there is
no flag or environment variable to point it at one — so this is the one
harness whose wiring is a file rather than a session switch. By default
a Hermes harness runs in a profile Skein owns, `skein`
(`<Hermes root>/profiles/skein`). On first spawn Skein creates it with
`hermes -p default profile create skein --no-alias --no-skills` (some
Hermes versions seed a config from the root config, others write none;
when the profile's `config.yaml` is missing Skein writes it itself), and
adds a `skein` entry to its `config.yaml`, wrapped in `# skein:begin` /
`# skein:end` markers:

- `url: ${SKEIN_REVIEW_URL}`
- `Authorization: Bearer ${SKEIN_REVIEW_TOKEN}`
- `X-Skein-Harness: ${SKEIN_HARNESS_ID}`

The entry interpolates the same variables as the other harnesses, so a
stale file points at nothing once Skein is closed. Your root
`config.yaml` and `.env` are **never written**. A profile does not read
the root `.env`, so the provider key has to reach the `skein` profile
through the spawn environment (Settings → Environment).
Switching Hermes injection off in Settings removes Skein's entry from
the `skein` profile again, and deletes that `config.yaml` when Skein's
entry was all it held (Hermes runs fine without one; switching back on
recreates it).

If you pick a profile of your own instead, Skein adds the entry only
after a consent dialog that shows exactly what will be inserted. The
insertion is byte-exact (the rest of the file is untouched) and it
stays afterwards; outside Skein the variables are unset, so it is inert.

The mail nudge (#625) reaches a Hermes harness through the same gate (the
daemon's, since #733) as Claude and opencode: only while its hook telemetry is attached
(authoritative), the review entry is injected and the terminal is in
bracketed-paste mode. A Hermes without hooks (screen-read only) is never
nudged; it can still call `read_messages` itself.

## Where the code is

Since #582 the `agent_api/` and `review_surface/` files below live in
`crates/skein-daemon/src/`; the app keeps only the Tauri command wrappers
(`app/src-tauri/src/agent_api/commands.rs`).

| file | what it owns |
| :-- | :-- |
| `agent_api/state.rs` | shared state, the `skein://review-changed`, `skein://harness-permission`, `skein://harness-session-start` and `skein://mail-changed` (#327) events, `HarnessIdentity` |
| `agent_api/auth.rs` | `Origin`, bearer, token → room, archived/revoked (revoked is checked first) |
| `agent_api/token_lifecycle.rs` | the room-store observer that revokes a room's token when it is archived or removed (#734) |
| `agent_api/daemon_handles.rs` | how the verbs reach the room store, the harness runner and the harness config (#734) |
| `agent_api/verbs.rs` + `verbs/` | the twenty-three verbs (`context_status` in `verbs/context_status.rs`, #689) — the whole testable core, including the mailbox (#327, plus `message_history`, #364), the cross-room reads (#354, #356), `create_room`/`close_room`/`open_harness`/`close_harness` (#330, #411; run in the daemon since #734 by `room_create/`, `room_close.rs`, `harness_control.rs`, `harness_build.rs`, `close_apply.rs` and `room_naming.rs`) and the design-pane verbs (#512) |
| `agent_api/mcp.rs` | JSON-RPC, the tool schemas, the resolve/approve refusals, the `archive_room`/`remove_worktree`/`delete_room` refusals (#411) and the folder-trust refusals (#1120) |
| `agent_api/http.rs` + `http/` | the routes, including `/api/messages` and `/api/messages/history` (#327, #364), `/api/rooms`/`/api/rooms/{id}`/`/api/harnesses` (#356), `/api/harness/permission` (#86), `/api/harness/session-start` (#273) and the Hermes hook routes (`http/hermes_hooks.rs`, `hermes_event.rs`, #625) |
| `agent_api/tests.rs` + `*_tests.rs` | `tests.rs` holds the shared fixtures; the `*_tests.rs` siblings hold the tests by concern: scoping, both prohibitions (`refusal_tests.rs`), lifecycle, real HTTP |
| `review_surface/signoff.rs` | the sign-off itself, and the staleness rule (#214) |
| `harness_config.rs` | what Skein injects at spawn so a CLI finds all this (#215) |
| `harness-config/` | the shipped plugin + opencode config themselves |

Anchoring is **not** reimplemented here: `get_comment` and `get_diff`
call `review_surface::query::file_impl`, the same function the pane
calls, so the agent and the reviewer can never be looking at two
different answers to the same question.
