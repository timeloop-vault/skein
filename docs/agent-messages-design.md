# Agent messages: a place for what the user should read

Status: design, nothing built. D1 to D5, D25, D26 and D29 below were decided by Stefan
on 2026-12-31; D26 is the version to try first. Every other point is the designer's
decision, given with its main alternative, and open to being overturned.

Issue: none yet. Related: [agent-api.md](agent-api.md) (the verbs, tool groups and
errors), [structured-mode.md](structured-mode.md), [remote-mode.md](remote-mode.md)
(hosts and `PROTO_VERSION`), [mobile-client-design.md](mobile-client-design.md), and the
[mockup](design/skein-agent-messages/agent-messages-mockup.html).

What an agent wants the user to read, such as a result or something to look at, scrolls
away in a terminal full of text. Skein gets a **Messages** tab in the right pane, one per
room, that agents fill through a Skein MCP tool. Every message has a key. There is one
card per key, a later message with the same key replaces it, and the newest card is on
top. The tab is read-only: the user reads there and answers in the harness.

**Rule of the design: Skein gives no key a meaning.** A key is free text that the agent
picks. A closing summary under one key and a note that needs a look under another is only
an example of what one agent setup might post. Which keys exist is the setup's business.

## The picture

```mermaid
flowchart TD
    agent["Agent in a harness"] -- "1" --> tool["post_user_message (MCP)"]
    tool -- "2" --> daemon["Daemon: limits, one card per key"]
    daemon -- "3" --> table["user_messages table"]
    daemon -- "4 on post, seen, remove" --> event["skein://user-messages-changed"]
    event -- "5" --> tab["Messages tab: one list, newest first"]
    table -- "5 List, Revisions, Counts" --> tab
    user["User"] -- "6 reads" --> tab
    tab -- "7 MarkSeen, Remove" --> daemon
    others["Phone, or app on another machine"] -- "8 same requests" --> daemon
    user -. "9 answers in the harness, not in the tab" .-> agent
```

Figure 1: the path of one message. Renders "Decisions" below (D3, D4, D9, D13 to D16,
D25 to D27, D29, D36 to D39); the text is authoritative. The look of the tab is in the
[mockup](design/skein-agent-messages/agent-messages-mockup.html).

1. An agent calls `post_user_message`.
2. The daemon checks the limits. If the key has a card, the message replaces it.
3. The daemon stores it in the `user_messages` table.
4. The daemon emits `skein://user-messages-changed` with the room id, after a post and
   after a seen mark or a removal.
5. The app reads the room's cards and the unread counts, and draws one list.
6. The user reads them.
7. When the tab is shown and the window is focused, the app marks the room's current
   cards seen, and any card that arrives while it stays shown (D26). It removes a card
   when the user asks. Both name the rows the user was looking at (D37).
8. Another client uses the same requests; the phone gets all but `Remove` (D39). A room on
   another machine works the same way, inside that machine's daemon.
9. Nothing flows from the tab back to the agent. The user answers in the harness.

## How a key works

The tab is one list of cards, one card per key. The card posted or updated last is on
top.

An example with the keys `x`, `y` and `z`, in an empty room:

1. A message with key `x` arrives. There is one card.
2. A message with key `y` arrives. There are two cards, `y` on top.
3. Another message with key `x` arrives. Its text replaces the text of the `x` card. The
   old text becomes an earlier version. `x` moves to the top and is unread (D26).
4. A one-off note arrives under a new key, `z`. There are three cards, `z` on top.

| after step | list (top to bottom) |
| :-- | :-- |
| 1 | `x` |
| 2 | `y`, `x` |
| 3 | `x` (revision 2), `y` |
| 4 | `z`, `x` (revision 2), `y` |

There is no way to post without a key, and no separate step to keep a card: the key does
it.

## Rejected models

Three models were turned down. A thread only, where a corrected summary piles up as a
second card. A pinned section on top of a thread, chosen first from the mockup and then
turned down by Stefan: "pinned" promised a fixed place while the cards moved, and messages
with and without a key were two concepts to learn. A fixed place per key, never chosen:
the newest update would not be on top.

## Decisions

### Model

**D1. A new tab in the right pane, filled through a Skein MCP tool.** (Stefan.) Agents
write it; the user reads it.

**D2. Each room shows its own messages.** (Stefan.) A combined list across rooms may
come later (D40).

**D3. A key is required, and there is one card per key.** (Stefan.) A message with the
key of an existing card replaces the whole earlier message. Nothing is appended. A post
without a key is refused with `missing_key`.

**D4. One list, the newest on top.** (Stefan.) The card posted or updated most recently
is first. A replaced card moves to the top and is unread again: it counts outside if the
tab is not shown, and it gets a dot (D26).

**D5. Skein gives no key a meaning.** (Stefan.) No built-in keys and no per-key
rendering. The examples in this doc appear nowhere in Skein's code, tool description or
UI.

**D6. A one-off note uses a key of its own.** The tool description says: reuse a key to
update a message, use a new key for a new subject. Alternative: the daemon makes a key
when none is given. Then "required" is not true, and agents never learn to reuse one.

**D7. Keys are per room, and any harness in the room may replace a card.** The daemon
knows the calling harness only from the unverified `X-Skein-Harness` header
([agent-api.md](agent-api.md), "Identity"), so "only the same harness" cannot be
enforced, and a lead agent can own one summary. The card shows who posted the current
revision. Alternative: keys scoped per harness, which gives two "summary" cards in a
two-agent room.

**D8. A replace keeps the earlier versions.** 5 per key, besides the current one, behind
an "N earlier versions" control. So a replace always leaves a trace: the card is unread
again and the previous text is one click away. But the history is bounded: the sixth post
under a key pushes the oldest earlier version out, and a hundred new keys can push any
card out. The rate limit (10 posts a minute) is what slows that. This is a known limit,
not a guarantee. Alternative: overwrite in place, which is cheaper and leaves no trace.

The control works like this (Stefan, from the mockup). A click on "N earlier versions"
opens the earlier versions inside the same card, under the current text, newest first.
Each one shows a small "earlier version" label, its time, its sender and its full text,
drawn dimmer than the current text and with a rule down its left side, so old and current
cannot be confused. The control then reads "Hide earlier versions", and a second click
closes them. There is no marking of what changed between versions. Folding the card hides
them too. Whether they are open is not remembered across visits or restarts, and they
never have a dot or count as unread. Opening them in one card changes nothing in another card.

**D9. Only the user removes.** No agent verb deletes a card, although the caps can push
text out (D8). To withdraw something, an agent posts a correction under the same key. A
removal takes a second click to confirm, has no undo, and takes the earlier versions with
it. Alternative: an agent may delete the cards of its own room.

**D10. A key the user removed is free again.** A later post with that key starts a new
card at revision 1. An agent setup that always posts its summary under one key must keep
working after the user tidied up. Alternative: a removed key stays blocked for the room,
so an agent cannot bring back a card the user threw away.

**D11. The tab is called "Messages", comes after Live Context and Review, and is always
there.** The Design tab is not always there; the tab list is fixed in
`app/src/RightPane.tsx`. Posting never changes which tab a room shows. An empty tab says
"No messages yet." and, in one line, that agents post here through `post_user_message`.
It does not try to say why it is empty. Alternative: explain why no harness can post,
which needs the app to know each harness's injection state.

**D12. What a card shows.** Its heading (the title, or the key when there is no title),
the key as small secondary text, a sender chip, the time of the current revision, "N
earlier versions" when there are any, and an unread dot (D26). The key is always shown,
so the user sees what the agent called it. A title is one line of plain text, and the daemon
strips newlines, control characters and bidi control characters from it and from the
stored harness name.

The user can fold a card to its header line. This is remembered per room and key on this
client. A card with a dot starts open. The user can still fold it during the visit; the
card folds at once and that is remembered. Being seen does not fold a card; only the user
does. After an updated card loses its dot, the remembered fold applies again, so this
happens between visits and not under the user's eyes. A card has no size cap: the list
scrolls. Alternative: cap the height of a card and scroll inside it.

### Several harnesses

**D13. One list per room, all harnesses together, with a sender chip.** Each message
stores the harness name and kind as they were when it was posted, as mail keeps the
sender's name, so it still reads right after the harness is closed. The chip is display
only (D7). Alternative: one list per harness, which makes the user look in several
places.

### The tool

**D14. The tool is `post_user_message`.** It says who reads and that it only posts.
Alternative: `notify_user` (wrong, it does not notify) or `post_message` (too close to
`send_message`, which is agent-to-agent mail).

**D15. Three arguments.** The required key is Stefan's (D3). Alternative: a title that is
required too, which makes a short note longer to post.

| argument | required | value |
| :-- | :-- | :-- |
| `key` | yes | 1 to 64 characters of `a-z 0-9 . _ -` |
| `body` | yes | Markdown, not empty, at most 16 KiB |
| `title` | no | one line of plain text, at most 80 characters (Unicode scalar values) |

**D16. The limits are those of notes for a person.** Alternative for the card cap:
refuse a new key until the user removes cards, and an unattended agent is then stuck.

| limit | value | at the limit |
| :-- | :-- | :-- |
| body size | 16 KiB (mail allows 64 KiB) | refused, `too_large` |
| empty body | not allowed | refused in prose, as mail does |
| no key | not allowed | refused, `missing_key` |
| bad key | empty, over 64 characters, or other characters | refused, `invalid_key` |
| long title | over 80 characters after stripping (D12) | refused, `title_too_long` |
| empty title | empty after stripping | accepted, counts as no title |
| posts per room | 10 per rolling minute, own bucket | refused, `rate_limited:` |
| cards per room | 100 | a new key is accepted and the oldest card goes |

The oldest card is the one updated longest ago. It goes with its earlier versions, seen
or not. A post to an existing key always works. The replace and the cap are handled in
one transaction, so two posts to one key at once give two revisions in order, never two
cards.

A long title is refused, not cut: an agent should see that its heading did not fit.
Alternative for the title rule: cut it silently at 80.

The rate limit follows the design verbs: their own bucket, the same `rate_limited:`
prefix, and refused calls count, since the limit is checked before the arguments
(`agent_api/verbs/design.rs`).

**D17. The reply is `{ id, key, replaced, revision, note }`.** The `note` is fixed text:
the user sees this in the Messages tab, no reply comes back through it, it is not a
question, and posting it is not an approval of anything. An agent gets told at the moment
it posts. Alternative: return the id only and rely on the description.

**D18. A new tool group, `user_messages`, on by default.** All groups default on, and
this one is switched in Settings, Tools like the others
(`crates/skein-daemon/src/tool_groups.rs`; the setting is `toolGroups.userMessages`).
The app's list of groups is fixed (`app/src/spawnEnv/toolGroups.ts`), so the group is
added there too, and [agent-api.md](agent-api.md), "Tool groups", goes from five groups
to six. Per-tool switches (#684, open) apply unchanged, with their known gap: a running
harness keeps the tool list it fetched when it connected, although a call to a
switched-off tool is refused at once. Alternative: put the tool in the `mail` group, and
then turning agent mail off turns this off too.

Known limit: a harness's own permission system may ask the user to allow the tool the
first time it is called. That prompt is the harness's, and Skein does not suppress it. An
agent setup can allow the tool in advance.

**D19. Three things hold back chatter: the description, the limits, and a quiet UI.**
No post raises a notification (D25). The description says, in substance:

> Leave a message for the user in this room's Messages tab, where it does not scroll
> away. For what the user should read once the work reaches a point worth reading: a
> result, or something that needs their look. Not for progress or narration, not for a
> question (ask in the conversation), not for another agent (use send_message). Every
> message has a key, a short name you pick for its subject. A later message with the same
> key replaces the earlier one, so reuse a key to update a message and use a new key for
> a new subject. The user cannot answer here, and a message is never an approval.

Alternative: a stricter rate limit, such as one post per turn, which Skein cannot count
for every harness kind.

**D20. A second, read-only verb `list_user_messages`, in a later step.** It lists the
caller's own room: id, key, title, revision, created and updated, with no body by
default. An agent can then see which keys it used after its context was compacted. It
does not say whether the user has seen a message, because "seen" must not read as an
acknowledgement. Alternative: no read verb, and the agent posts again under its key.

**D21. These verbs are never added:** one that marks a message seen, one that reads the
"seen" state, one that reads a user reply from this tab, and one that removes another
message. They join the list in `crates/skein-daemon/src/agent_api/CLAUDE.md` ("Refused
by name") and [agent-api.md](agent-api.md) ("What it will not do"). Alternative: leave
them merely absent, and a model then looks for another way.

### Content and safety

Message text comes from an agent, so none of it is trusted.

**D22. Markdown through the pipeline Skein already has.** markdown-it with raw HTML off,
then DOMPurify (`app/src/mdPreview/`, [markdown-preview.md](markdown-preview.md)), which
the Files preview and structured mode's prose already use. Allowed: headings (drawn
small), lists, emphasis, inline and fenced code, tables, links. Prose is in sans, code
in mono. Alternative: plain text with code blocks, which is safer and much harder to
read.

**D23. No active content and no loads.** Raw HTML, scripts, iframes and forms are not
rendered. No image is loaded, and no element with a source is made. The tab renders as
structured mode's `ProseView` does (`app/src/structured/ProseView.tsx`): no image loading
and no Mermaid, so a Mermaid block shows as code. What stands where an image would be is
the renderer's own placeholder (`app/src/mdPreview/mdRender.ts`):

- a remote image shows the text "image not loaded (remote)" with its alt text, or its
  address when it has none;
- an image from the worktree becomes an `img` element with no `src`, which shows at most
  its alt text;
- any other image shows its alt text.

Alternative: load images from the worktree, deferred because it needs a size and path
rule.

**D24. Only a Markdown link is a link to a file or a room, and it acts only on the user's
click.** A bare path or file name is never linked. The shared renderer does link a bare
web or mail address, and that follows the first rule below.

- **Web.** `http`, `https` and `mailto` open through the OS opener. This is the Files
  preview's rule: the renderer writes no `href` or `src`, the target is checked again at
  click time, and any other scheme does nothing
  ([markdown-preview.md](markdown-preview.md), "The pipeline").
- **File.** The target is a path relative to the room's folder, with an optional `:line`.
  A leading `/`, a `..` that leaves the worktree, or a path that resolves outside the
  worktree after following symlinks is not a link. The check is on the real path, not on
  the text (`fs.resolvePaths` is the precedent, `dispatch/CLAUDE.md`). It opens in the
  room's Files harness. A room without one does nothing: a click on untrusted text does
  not open a harness.
- **Room.** A Skein room link, the `url` agents get from `list_rooms`, focuses that room
  only if the room is open. It never reopens an archived room and never starts a harness.
  A `harness` part may select a harness of that open room. Only this build's own scheme
  is accepted. This is deliberately narrower than a link clicked in a terminal, which
  reopens an archived room first ([agent-api.md](agent-api.md), "Room and harness
  links"; `app/src/openRequest.ts`), because this text is untrusted. The tab handles the
  click itself.

File and room links need a renderer change. The shared classifier (`classifyLink`,
`app/src/mdPreview/mdTargets.ts`) is what `link_open` in `mdRender.ts` asks about every
link. Today it answers "blocked" for the `skein:` schemes and for a relative target with
a colon in a path segment (`dir/file.rs:88`, and also `file.rs:88`). It reads a leading
`/` as relative to the room's folder. So the classifier needs a mode for this tab. The
tab's rule that a leading `/` is not a link differs from the Files preview.

Alternative: web links only, as structured mode's prose does today.

### Attention

**D25. Unread marks only.** (Stefan.) A count on the Messages tab and a mark on the
room's tab in the room strip. No OS notification. A post never takes focus and never
switches room, harness or right-pane tab. OS notifications stay as they are.

**D26. Opening the tab clears the count; the dot stays for the visit.** (Stefan, to be
tried first.) This is the "stay for the visit" rule. It is the version to try first, and
it may change after use. There are two marks with two jobs. The count outside (on the
Messages tab, on the room's tab in the room strip, and summed on a repository group's
tab) says "there is something new in there". The dot on a card says "this one is new".

- **The count clears when the user opens the tab.** When the Messages tab is shown, in the
  active room, with the window focused, every current card of the room is marked seen. The
  count goes to zero on every client. A card that arrives or is replaced while the tab is
  being shown is marked seen at once too, so the count stays at zero while the user is
  looking. With the window not focused, it is marked when the focus comes back.
- **The dot stays for the visit.** A card gets a dot if it was unseen when the visit
  began, or if it arrived or was replaced during the visit. It keeps the dot for as long
  as the user stays on the tab. A visit ends when the Messages tab is no longer shown:
  another right-pane tab, another room, or the right pane hidden. The window losing focus
  does not end it. On the next visit those dots are gone, and only cards that came since
  have one. The dot is the client's own state for the visit; it is not stored.

The daemon writes `seen_ms`, so it is the same on every client; mail's `read_ms` is the
precedent. Browser storage per client would let a phone and a desktop disagree. The UI
word is "unread" and the stored fact is "seen": Skein knows the tab was opened with the
card in it, not that the card was read. A known cost of this version: a card far down the
list that was never scrolled to also loses its dot on the next visit. Alternative: the
dot stays until the user clicks the card, with a "mark all as read" control, so counts
mean "not dealt with yet"; or marking by time on screen, where the dot is gone before the
user has looked.

**D27. The room strip gets its own small count beside the room name.** The existing
marks do not fit. The attention dot means "new room" and is cleared as soon as the room
becomes active. `.tab-badge` counts pending harness notifications. A message must stay
unread until the tab was shown. The mail mark on a harness tab is the precedent for a
count on a tab. A repository group's tab shows the sum of its rooms' unread messages with
the same mark, as `app/src/GroupTab.tsx` sums the other badge, so a room that is not on
screen still shows. Alternative: add the number into `.tab-badge`.

**D28. A message is never a question and never an approval.** The tab has no button that
acts on the work: only fold, earlier versions and remove. Questions and permission
requests keep their own dialogs, and the review sign-off is untouched. Alternative:
action buttons chosen by the agent, which would be a second approval path.

### Read-only

**D29. The user answers in the harness.** (Stefan.) The tab has no reply box.

### Relation to Live Context, #224 and agent mail

**D30. Live Context is the record, Messages is the agent's choice.** Live Context shows
automatically what a harness did. Messages holds what an agent chose to tell the user. A
post also writes one compact Live Context row with the title, or the key, and no body,
for the timeline, as `send_message` does. That row is a later step. Alternative: show
messages only as Live Context rows, where they scroll away again.

**D31. It is not #224 (an agent raising a review comment, open).** A review thread is
anchored to code, lives in the review loop and is covered by the sign-off. A message is
not anchored, gates nothing and is outside the sign-off. Neither replaces the other, and
nothing here decides #224. Alternative: one mechanism for both, which would pull
free-standing notes into the sign-off.

**D32. It is not agent-to-agent mail.** `send_message` is for agents, wakes the receiver
and is read by an agent. A message here is for the person and wakes nobody. Status
reports to a directing agent stay mail (`app/src/reportedStatus/`, #913). Alternative:
let mail take "the user" as a receiver.

### Structured mode and harness kinds

**D33. A harness can post when it has Skein's MCP server.** See the table. Skein's
injection can be switched off in Settings, and then the harness cannot post.
Alternative: a relay for `remote` harnesses, proposed and not planned.

| kind | can post | why |
| :-- | :-- | :-- |
| `claude`, PTY | yes | Skein's plugin brings the MCP server |
| `claude`, structured | yes | same plugin ([structured-mode.md](structured-mode.md)) |
| `opencode` | yes | injected `OPENCODE_CONFIG` |
| `hermes` | yes | entry in Skein's own Hermes profile |
| `copilot` | no | no MCP configuration Skein can inject |
| `remote` | no | no injection over ssh ([remote-harness.md](remote-harness.md)) |
| shell | no | no injection; see below |
| `files`, `design` | no | not agents |

The shell left after `claude` or `opencode` exits still carries the configuration, so an
agent started by hand there can post (`crates/skein-daemon/src/harness_config.rs`).

**D34. The structured view does not show the messages inline in the first version.** The
Messages tab is the one place. Whether the transcript gets a one-line marker ("posted a
message") belongs to the structured view redesign, #1198 (open). This design only asks
that it be a marker pointing at the tab, not a second copy. Alternative: the full card
in the transcript as well.

**D35. No fallback for a harness without the tool**, such as showing its last message.
Nothing collects a harness's final text per turn today: structured mode reads the
`stopReason` and streams chunks, and a PTY has no notion of a last message at all. A
fallback would also put text in the tab that no agent chose to put there. Alternative: a
last-message fallback for structured sessions only, proposed and not planned.

### Storage and wire

**D36. The daemon owns the messages, in a new sqlite table `user_messages`.** They must
outlive the app and be the same for every client. The table is made with the "create if
missing, add columns by `table_info`" pattern (`crates/skein-daemon/src/db/`). It is not
in the Room JSON, so the persisted-field trap (#167) does not apply. Alternative: a
field in the Room record, which would rewrite the whole room on every post.

| column | holds |
| :-- | :-- |
| `id` | row id; every revision is its own row with its own id |
| `room_id` | the room; needs an index leading with it |
| `harness_id`, `harness_name`, `harness_kind` | the sender, as it was at post time |
| `key` | the card this row belongs to |
| `title` | nullable |
| `body` | Markdown |
| `revision` | counts up per key |
| `created_ms` | when this revision was posted |
| `seen_ms` | nullable; when the tab was first shown with this row (D26) |
| `superseded` | the row is an earlier version |

**D37. One new request group and one event, with one `PROTO_VERSION` bump.**
`UserMessagesRequest` has:

| request | names | does |
| :-- | :-- | :-- |
| `List` | room | the current revision of every card, with body and seen mark |
| `Revisions` | room, key | the earlier versions of one card |
| `Counts` | nothing | unread cards per room of the daemon, for the room strip |
| `MarkSeen` | room, ids | marks those revisions seen |
| `Remove` | room, id | removes the card and its earlier versions |

`List` has no "since" argument: it is at most 100 cards. `Counts` counts only current
revisions with no seen mark; earlier versions never count. `MarkSeen` names the room and
a list of row ids: the cards current when the tab was shown, or the card that arrived
while it was shown (D26). `Remove` names the room and one row `id`, of the revision the
user was looking at. A row id that is no longer the current revision of a card (replaced,
removed, or the key reused after a removal or a cap drop) does nothing: `MarkSeen` marks
nothing for it, `Remove` removes nothing, and the client shows what is current. Not (key,
revision): a removed key starts again at revision 1, so that pair can name a different
message later.

The event is `skein://user-messages-changed` with the room id. It is emitted on a post,
on `MarkSeen`, on `Remove` and when the cap drops a card. A client reacts by reading
`List` and `Counts` again, which is what makes "seen or gone on every client" true.

A new request variant changes the wire form, so it needs a bump from 18 to 19
(`crates/skein-proto/CLAUDE.md`, "Rules"). 18 is in the released v0.5.27, so the change
cannot join it. If another unreleased change has moved to 19 by then, this joins that
number. Events are named strings with a string payload, so the event adds no wire type.
The bump strands paired remote hosts until each runs `skeind update`, and the release
notes must say so ([remote-mode.md](remote-mode.md), "Release-notes rule"). The MCP tool
is not on this wire: only showing messages in the app needs the bump. All requests go in
the first step, so the feature costs one bump. Alternative: an incremental `List` with
"since", which cannot express a removal or a seen change.

**D38. A room on another machine keeps its messages in its own daemon.** The app reads
them with the same requests and daemon-qualified keys (`app/src/CLAUDE.md`). A paired
client is allowed them; a daemon peer is refused. All but `Counts` name a room and no
path, as mail's unread read does. `Counts` names no room, so for a paired client the
handler keeps only the rooms its scope covers, as `structured.questions` without a
harness id does (`crates/skein-daemon/src/dispatch/CLAUDE.md`, "Origins").
Alternative: copy messages to the local daemon.

**D39. The phone (#1171) gets `List`, `Revisions`, `Counts` and `MarkSeen`.** `MarkSeen`
names row ids, as on the desktop (D37), and the rule of D26 holds: opening a room's list
clears its count, and the dots stay until the user leaves the list. On a phone "window
focused" means the app is in the foreground: a list left open in a backgrounded app marks
nothing, and backgrounding does not end the visit. They join the mobile
set of [mobile-client-design.md](mobile-client-design.md) (M4 and M5), which may only
grow. A read-only list suits a phone. Push for messages is not part of this; it would be
decided with the approval notifier (#587). Alternative: keep messages off the phone at first.

**D40. A combined list across rooms fits later.** `Counts` already gives the per-room
numbers. The list would add one request returning recent messages across rooms. It is
not designed here. Alternative: design it now, before one room's tab has been used.

### Retention and deletion

**D41. Fixed caps and no expiry by age.** Per room: 100 cards, 5 earlier versions per
card besides the current one, 16 KiB per body. That bounds a room at about 9.4 MiB of
text (100 x 6 x 16 KiB). The cap (D16), the user's remove and deleting the room are the
ways out. Alternative: expire by age, which can drop an unseen message even in a quiet
room.

**D42. Archiving keeps the messages, deleting the room removes them.** The room's token
is revoked on archive, so nothing new is posted, and reopening shows them again.
`DeleteRoom` deletes the room's `user_messages` rows itself, in the same command. The
table also joins `ROOM_KEYED_TABLES` (`db/sweep.rs`), only as a safety net: the orphan
sweep runs on the daemon's first load, not at delete time. Like mail, the table is left
out of the `.bak` snapshots: it joins `SNAPSHOT_EXCLUDED` (`db/snapshots.rs`).
Alternative: rely on the sweep, as mail does, and the rows of a deleted room then linger
until the daemon restarts.

## Questions this design had to answer

| question | decisions |
| :-- | :-- |
| Append or replace, and the order | D3, D4, D6, D8 |
| Who may replace or remove: same harness, any harness, the user | D7, D9, D10 |
| Several harnesses: one list or several, how the sender shows | D13 |
| Tool name, arguments and return value | D14, D15, D17 |
| Size and rate limits | D16 |
| Tool group and its default (#684) | D18 |
| How agents are kept from chatter | D19 |
| Markdown, code, links to files and rooms, images | D22, D23, D24 |
| Untrusted text; a message is never an approval | D23, D28 |
| Unread mark, notification, focus | D25, D26, D27 |
| Answer from the tab; questions and permissions | D28, D29 |
| Live Context, #224, agent mail | D30, D31, D32 |
| Structured view, and a fallback without the tool | D33, D34, D35 |
| Who stores it, `PROTO_VERSION`, other machines, phone | D36, D37, D38, D39 |
| Limits, and what deleting a room does | D41, D42 |
| A combined list across rooms later | D40 |

## Implementation issues

No GitHub issue exists yet. Smallest useful step first. Steps 1 and 2 together are the
first useful step.

**1. Daemon and wire.** The `user_messages` table, `post_user_message` (required key,
replace, earlier versions, caps, rate limit), the `user_messages` group with its
Settings, Tools entry, the five requests and the event, `DeleteRoom` removing the rows,
the sweep and snapshot lists, the never-add list and [agent-api.md](agent-api.md). This
step carries the one `PROTO_VERSION` bump, so the next release notes must tell users to
update their hosts. Done when a post from a harness is stored, a same-key post replaces
it, each limit does what D16 says (including `missing_key`, `invalid_key`,
`title_too_long` and an empty title stored as no title), the five requests answer,
`MarkSeen` and `Remove` change nothing for a row id that is no longer current, and
deleting the room removes the rows at once.

**2. App.** The Messages tab with one list, newest first, Markdown rendering, sender
chips and the empty state, for local and remote rooms. Done when a posted message
appears without a reload, in a local room and in a room on a remote host, and nothing in
it loads or runs.

**3. Unread.** Seen marking, the count on the tab, the mark on the room strip and on a
repository group's tab, and the dot on a card (D26). Done when opening the tab clears the
counts on every client, the dots of that visit stay until the user leaves the tab, and on
return only newer cards have a dot. Also: a card that arrives during a visit gets a dot
while the count stays at zero, and with the tab shown in an unfocused window the count
stays up until focus returns.

**4. User controls.** Fold memory, earlier versions and remove. Done when a folded card
stays folded after a restart, a click opens a card's earlier versions inside it and a
second click hides them (D8), and a removed card is gone on every client.

**5. Links.** File links into the Files harness, and room links. This changes the shared
renderer: `classifyLink` gets a mode for this tab that allows `:line` and room links and
refuses a leading `/`; the Files preview stays as it is (D24). Done when a `path:line`
link opens the file, a path outside the worktree is not a link, and a room link focuses
an open room and does nothing to an archived one.

**6. `list_user_messages` and the Live Context row.** Done when an agent can list its
room's messages without bodies or seen state, and a post shows as one row in the feed.

**7. Phone.** Add the reads and `MarkSeen` to the mobile set, under #1171. Done when the
phone lists a room's cards with their dots, shows the unread counts, and opening a list
clears its count.

Proposed, not planned:

- A combined list across rooms.
- A last-message fallback for structured sessions.
- A transcript marker (belongs to #1198).
- A relay for `remote` harnesses.

## What an agent setup must change to use it

Skein only offers the tool. An agent setup decides which messages are posted and under
which keys.

- The chat reply stays complete. The post is a copy for reading.
- Approvals and questions stay in the harness, because the tab is read-only and a message
  is never an approval. A post never counts as having asked the user anything.
- Give the tool only to the agent that talks to the user.
- When the tool is absent (not in a Skein room, or the group is off), skip it silently.
- No progress posts. Reuse a key to update a message; use a new key for a new subject.
- A text over 16 KiB is posted as its start, with a pointer to the conversation.
