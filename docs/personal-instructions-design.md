# Personal instructions: the user's own rules, added to harnesses

Status: design, nothing built. P1 to P18 below were decided by Stefan on 2026-12-31. The
points under "Proposed decisions not put to the user" are proposals.

Issue: none yet. Related: [agent-api.md](agent-api.md) (how Skein injects into a
harness), [remote-mode.md](remote-mode.md) (hosts and their security model).

Project files (`CLAUDE.md`, `AGENTS.md`) mix team rules with one person's working
preferences, and every reader gets both. A gitignored `CLAUDE.local.md` does not reach
new worktrees or other machines. Skein is the constant across all of them.

**Personal instructions** are the user's own rules for working with agents, for example
"Answer in short sentences" or "Ask before adding a dependency". They are stored in
Skein, added to a harness when it starts, in every worktree and on every machine that
has them, and never enter the repository.

Every claim about a tool is marked:

- **TESTED**: run live, with the version stated.
- **READ**: from docs or source, not run.
- **ASSUMED**: neither. To be checked before it is relied on.

## The picture

```mermaid
flowchart TD
    store["Rule store in the daemon"] -- "1" --> compose["Compose for one harness"]
    compose --> hooks["Claude Code hooks"]
    compose -- "4" --> file["opencode instructions file"]
    compose -. "5" .-> none["Other kinds: nothing"]
    hooks -- "2 SessionStart" --> cmain["Claude main agent"]
    hooks -- "3 SubagentStart" --> csub["Claude subagents"]
    file -- "4" --> omain["opencode main agent"]
    file -- "4" --> osub["opencode subagents"]
```

Figure 1: how the text reaches a harness. Renders "Compose", "Claude Code", "opencode"
and "Other kinds" below; the text is authoritative.

1. The daemon composes the text for one harness from its rule store: one heading line,
   the "everywhere" rules, then the rules of the room's repo.
2. Claude Code: a `SessionStart` hook asks the daemon for the text and hands it to the
   main agent.
3. Claude Code: a `SubagentStart` hook does the same for each subagent.
4. opencode: the daemon writes the text to a file and names that file as an instruction
   source to the process that serves the session. The main agent and subagents both read
   it.
5. Every other harness kind gets nothing.

## Decisions

Decided by Stefan, 2026-12-31.

### P1. Stored in Skein, synced between the user's machines

**Decision.** Rules are stored inside Skein, edited in its UI and synced between the
user's machines.

**Reason.** Skein is the one thing present across worktrees, repos, tools and machines.

**Rejected.** A private folder of markdown files.

**Cost.** Two desktops never sync directly (P18). Skein needs a store, an
editor, sync and an export. The rules are not a file the user can open with another
editor (P13 covers getting them out).

### P2. Subagents get all the rules

**Decision.** A subagent gets the same rules as the main agent.

**Reason.** A preference about how to work applies to whoever does the work.

**Rejected.** Main agent only; a separate, smaller set for subagents.

**Cost.** Claude Code needs a second hook, and every subagent spends context on the
rules.

### P3. Lines are kept short

**Decision.** Rules are short lines, and the UI says so.

**Reason.** Every harness and subagent carries the whole text.

**Rejected.** Treating rules as free-form documents.

**Cost.** Longer guidance belongs in a file the rule points at.

### P4. Two levels: everywhere, and this repo

**Decision.** A rule applies either everywhere or in one repo. There is ONE rule for
what identifies a project across Skein features: a repo recognised by its root commits,
the identity `room_gate` already computes (the root commits of a first-parent walk of
HEAD, `crates/skein-daemon/src/room_gate/CLAUDE.md`). Match = the root sets intersect.
`originUrl` is for display only. The same rule is shared with the per-project settings
store that is being built separately (first user: review sign-off on or off per
project).

The one difference is a room with no such identity (no git, or a shallow clone). There a
per-project **setting** falls back to the folder path on that daemon (the room's
`repoRoot`, else its `cwd`). Personal rules do not: such a room gets only the
"everywhere" rules, because a path means nothing on another machine.

**Reason.** The identity exists, is stored on the room and does not depend on where the
clone is.

**Rejected.**
- The git remote URL. A repo without a remote would have no repo rules, ssh and https
  forms need normalising, and a moved remote loses rules.
- One level only.
- The local checkout path as the key for both features: it does not carry across
  machines.
- Two different rules for the two features.

**Cost.**
- Works with no remote. Every clone, worktree and fork shares the repo's rules. A fork
  cannot have its own.
- A shallow clone or a non-git room has no identity and gets only the "everywhere"
  rules.
- A room made in a folder that is not yet a repo gets its identity at the next launch.
- A rewritten history or an orphan branch can have another root, so its rules no longer
  match.

### P5. The app carries the sync in the first version

**Decision.** Each daemon stores a copy. The app carries changes between daemons. Sync
over a daemon link comes later.

**Reason.** The app already connects to every daemon the user works with, as the user.

**Rejected for v1.**
- Daemon links. A link has no notion of "the same user on both ends", would need an
  opt-in per link and is a larger build.
- Both at once.

**Cost.** Two daemons that no single app connects to do not sync, even if they are linked
to each other. The daemon a desktop app uses is reached by that app only, so two desktops
never sync directly (P18).

### P6. No precedence text from Skein

**Decision.** Rules are appended as written. Skein does not say whether project or
personal rules win. A user who wants a rule to override the project file writes that in
the rule.

**Reason.** Skein cannot know which should win for a given rule.

**Rejected.** Text from Skein saying "project wins on code and safety, personal wins on
working style".

**Cost.** When the two disagree, the model decides.

### P7. One fixed heading line

**Decision.** One fixed heading line goes above the rules. It is the only text from
Skein. The editor and the per-harness view show it, so the user knows it is added. It
could become editable later. The wording is not yet agreed word for word; the proposal
is "Personal instructions from the user:".

**Reason.** In the Claude Code test the model described hook text as injected context
"rather than your instructions".

**Rejected.** No heading; more framing text than one line.

**Cost.** Whether the heading makes a model obey the rules better is not tested.

### P8. No agent access in v1

**Decision.** The agent API gets no verb for rules. Only the user, in the UI, creates,
edits or enables a rule.

**Reason.** A misunderstanding or injected text must not become a permanent rule.

**Rejected.** An agent verb that adds or edits rules.

**Cost.** The user types every rule. Note the limit of this decision: it closes the
agent API, it is not a sandbox. An agent with a shell runs as the daemon's user and
could reach the database or the local socket. A change made that way on the local daemon
goes out to allowed hosts like an edit of the user's. One made on a host waits for the
user's yes (P16).

### P9. Folder-scoped rules: not in v1

**Decision.** Revisit later.

**Reason.** Claude Code and opencode load a folder's instruction files only when the
agent reads a file there (READ for opencode; TESTED for Claude Code project files, as
recorded in the root `CLAUDE.md`). Skein has no hook for that moment.

**Rejected for v1.** Building folder scope now.

**Cost.** Meanwhile a repo rule can name the folder in its text. Doing it properly needs
a signal from each tool that a file in a folder was read, and a way to add text at that
point.

### P10. A hard size limit of 8,000 characters

**Decision.** What one harness can get (heading, everywhere rules and that repo's rules)
is at most 8,000 characters. The editor shows a counter, warns from 6,000, tells the
user to keep lines short and refuses to save past the limit. The check is "everywhere
plus this repo", for each repo separately. The limit is the same for every tool.

**Reason.** Claude Code's cap is 10,000 characters (see "Live test results"). Above it
the text is not in context.

**Rejected.**
- Warn only: rules would silently stop working in Claude Code.
- A limit per tool.

**Cost.** opencode could take more. Adding to "everywhere" can be refused because one
repo is already near the limit, so the editor must name that repo. How Claude Code
counts non-ASCII text is ASSUMED to match Skein's count.

### P11. Claude Code and opencode first

**Decision.** v1 covers Claude Code (terminal and structured mode) and opencode. Hermes,
the plain shell, the gh-copilot stub and `remote` (ssh and tmux) get nothing, and the
per-harness view says so plainly. The shell left after a Claude or opencode harness
exits gets the rules through the environment form Skein already uses there.

**Reason.** These two have a way in that was tested headless: Claude Code and opencode
v2. The Claude Code terminal TUI, structured mode, opencode v1 and the opencode TUI are
not tested, and testing them is the first step of their issues.

**Rejected.** Waiting until every kind is covered.

**Cost.** Hermes and remote ssh are later issues that start with research.

### P12. An edit reaches running harnesses when each tool picks it up

**Decision.** Skein always serves the current text. The per-harness view shows the text
and time of each delivery, and marks a harness whose last delivery is older than the
last edit.

**Reason.** It is what each tool does by itself, and the view makes the difference
visible.

**Rejected.** Fixing the text at harness start; a button that pastes a "rules changed"
prompt.

**Cost.** Harnesses differ in when they see an edit. See "When a change takes effect".

### P13. Export and import as markdown

**Decision.** Export writes all rules to one file the user chooses, grouped by level and
repo. Import shows what it would add or change before it applies.

**Reason.** A backup, and a way to reach a machine that is not linked.

**Rejected.** A live markdown folder as the store (P1).

An imported rule gets a new edit time, and a new id when the old id has a tombstone, so
what was restored is not deleted again at the next sync.

**Cost.** The file format must carry enough to match a repo again. The copies on other
daemons also act as backup.

### P14. Ask once per remote host

**Decision.** The local daemon always gets the rules. For each remote host the app asks
once: when it first has rules to send, or when the host holds rules the app's daemon
lacks. It remembers the answer and shows a switch on the host's card. A host switched off
gets nothing and its harnesses start without the rules.

**Reason.** Whoever controls a host can read what is stored there.

**Rejected.** Sending to every paired host without asking.

**Cost.** One prompt per host, and a host can be silently out of date for a user who
said no and forgot.

### P15. Both levels stay beside the standing-decisions design

**Decision.** A separate prompt set the user maintains outside Skein (the
standing-decisions design) holds cross-project lines for its own agents. Those lines stay
there. Skein keeps BOTH levels as designed here. Its "everywhere" level is for what should
also reach harnesses that prompt set does not cover, and for people who do not use it.

**Reason.** The prompt set reaches only its own agents. Skein reaches every Claude Code
and opencode harness it starts.

**Rejected.**
- Only the per-repo level in Skein.
- Skein as the one home for all lines: it would move lines that are maintained elsewhere,
  which is outside this design.

**Cost.** Duplicates are avoided by hand. A line in both places reaches an agent twice,
and Skein does not detect it.

### P16. Changes coming from a host need the user's yes

**Decision.** The app sends the user's edits to allowed hosts automatically. When a host
holds changes from elsewhere, that is, changes the user did not make through this app
since the two last agreed (see "Sync"), the app shows them ("this host has N changes") and
takes them only when the user accepts.

**Reason.** A rule that appears on a host (added by whoever controls it, or by an agent
with a shell there), or a host with a wrong or hostile clock, must not change the user's
rules on every machine. This keeps the intent of P8.

**Rejected.**
- Automatic merge in both directions.
- Sending only: a second computer's edits would never reach the first.

**Cost.** The user's own edits made elsewhere also wait for a yes. Until then the two
copies differ.

### P17. Shared hosts are not supported in v1

**Decision.** Personal instructions are for hosts only the user uses. This doc and the
once-per-host prompt say plainly:

- everything stored on a host (the rules of all repos and their display labels) is
  readable by whoever controls it;
- a daemon has one store, so two people's rules would mix;
- a person who said no still has harnesses there started with the other person's rules;
- the "no" is remembered per app, so another app that says yes writes rules there anyway.

**Reason.** A daemon has no notion of which person a rule belongs to.

**Rejected.** A refusal mark stored on the host; a store per person in v1.

**Cost.** Nothing enforces this; it is a warning. A store per person is later work.

### P18. Two desktops sync through a shared host

**Decision.** Two desktops never sync directly. They stay in step through a host that both
apps have paired. The operating system is not the real limit: a host is a separate skeind
service with its own data folder ([skeind-host.md](skeind-host.md)), and a desktop app
starts its own daemon without a listener
([skeind-p3-design.md](skeind-p3-design.md)). So on any OS the app reaches only its own
daemon and the hosts it pairs.

Example, with a Windows desktop, a Mac laptop and one Linux host that both apps have
paired and allowed:

1. The user edits a rule on the Windows desktop. Its app sends the change to the Linux
   host automatically.
2. The app on the Mac laptop, when it connects to the host, shows the change as incoming.
3. The user accepts it there, and the Mac's own daemon stores it (P16).

**Reason.** It works with the connections that exist today.

**Rejected.**
- Designing direct desktop-to-desktop sync now: nothing connects two desktop apps'
  daemons today.
- Marking a host as trusted, so that its changes are taken without asking: it weakens P16.

**Cost.**
- One "accept" on the desktop the user moves to.
- An edit made while the host is unreachable waits until that app next connects to it.
- With no shared host there is no automatic sync. Export and import moves the rules by
  file.
- Pairing desktop B as a host from desktop A puts the rules in B's host service. That is
  a different store from the one B's own app uses, so B's own rooms do not get them.
- Nothing relays on its own. Daemons never send rules to each other; only an open app
  moves them.

Also confirmed: the user can see exactly what text a harness was given (the per-harness
view), and personal text is never written into the worktree or a commit.

## Live test results

All runs were headless, one model per tool, mostly one sample per case. Test files were
kept outside the repository.

### Claude Code 2.1.358, `-p`, a small Claude model (haiku). TESTED

| What was tried | Result |
| --- | --- |
| `SessionStart` hook returning `additionalContext` | Reaches the main agent |
| Same, on resume and after `/compact` | Hook fires again (`source` = `resume`, `compact`); text is added again after the compact boundary |
| Same, for subagents (general-purpose, Explore) | Does not reach them: both said they had none |
| `SubagentStart` hook with `additionalContext` | Reaches both subagent types; they see only this hook's text |
| `--append-system-prompt-file` | See below; rejected |
| A 12,120 character `additionalContext` | Not in context: a notice naming a saved file and a preview of about 2 KB |
| Resume with unchanged text | No second copy in the transcript |
| Resume with changed text | New text appended, old stays; the model listed both, newest last |
| `CLAUDE_CODE_PLUGIN_DIRS` (the post-exit shell form) | Loads the hook like `--plugin-dir` |

- Both hooks are needed: one for the main agent, one for subagents.
- `--append-system-prompt-file` reaches the main agent and survives resume even without
  the flag (the session keeps a prompt snapshot). A changed file did not reach a resumed
  session, the text is lost after compaction unless the flag is passed again, and it
  never reaches subagents. Rejected as the mechanism for these reasons.
- The docs give the cap as 10,000 characters per string (READ).
- The injected text is stored in the session transcript (under the user's Claude folder,
  outside the repo) and shows in stream-json hook events, not in the plain result.
- `source` values seen: `startup`, `resume`, `compact`.
- Working shape: `SessionStart` and `SubagentStart` command hooks in `hooks.json` whose
  stdout is the JSON below, with the matching `hookEventName`.

```json
{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"..."}}
```

NOT TESTED:

- the interactive TUI, automatic compaction, `/clear`, forked sessions;
- subagents after resume or compaction, custom and plugin agent types, background
  subagents;
- structured mode, Windows, other models;
- whether a model **obeys** behavioural rules delivered this way. Only recall of a
  codeword was tested, and the model called the text injected context rather than the
  user's instructions (hence P7).

### opencode v2.7.0, `run`, one locally configured model. TESTED

| What was tried | Result |
| --- | --- |
| `"instructions": ["<absolute path outside the project>"]` in the `OPENCODE_CONFIG` file | Main agent, resumed session and session after compaction all see it |
| Same, for subagents (`explore` and a custom agent) | Both see it |
| Outside file, a project `opencode.json` entry and the project's `AGENTS.md` | All three seen together: the layers add up |
| Config in the server's environment, not the client's | Works |
| Config in the client's environment, not the server's | No effect |
| Editing the file under a running or resumed session | A system message "The instructions changed" is appended; old turns stay |
| A file of about 20,000 characters | Seen in full |
| `OPENCODE_CONFIG_CONTENT` (inline JSON), alone and with `OPENCODE_CONFIG` | Works; both `instructions` entries apply |

- After compaction the file stays a system prompt part.
- After a manual compaction on a long-running server, an edit arrived one turn late, 2
  of 2 times. Cause unknown.
- The `general` subagent could not be tested: that machine's own agent config denied it.
- So the config must be in the environment of the process that **serves** the session.

NOT TESTED:

- opencode v1.x (not installed). Whether v1 handles `instructions` and
  `OPENCODE_CONFIG_CONTENT` the same way is READ or ASSUMED only;
- the TUI, automatic compaction, a git project, a missing instructions file, an empty
  one, sizes above about 20,000 characters;
- a plain `opencode` started by hand that attaches to an already running background
  service. It is inferred to ignore the client's environment.

Sources read: <https://code.claude.com/docs/en/hooks>, `/sub-agents` and `/memory` on
the same site, <https://opencode.ai/config.json> and the `anomalyco/opencode`
repository.

## Proposed design

Built on the decisions above. Choices that no decision covers are listed again under
"Proposed decisions not put to the user".

### Store

Each daemon keeps the rules in its own sqlite database, one row per rule:

| Field | Content |
| --- | --- |
| `id` | UUID |
| level | everywhere, or a repo: its root commit ids and a display label |
| `text` | the rule as written |
| `enabled` | on or off |
| order | position chosen by the user |
| `updatedMs` | time of the last edit |
| deleted | tombstone marker, so a deletion can sync |

- The table is part of the database snapshots: it is user content
  (`crates/skein-daemon/src/db/CLAUDE.md`).
- A tombstone keeps the id and time and drops the text.
- One row has one edit time. A change of text, of `enabled` or of position bumps it. So a
  toggle or a reorder on one machine can replace a text edit made on another. That is a
  named cost; the incoming review shows it before anything is replaced locally.
- A daemon never stores an edit time later than its own clock: it clamps it, so a review
  never shows a time in the future.
- The row format leaves room for more without a redesign: an external id (the
  standing-decisions design gives each line an id) and record fields such as scope,
  tier, basis and dates, kept as records and not put into the injected text. v1 stores
  none of these. An optional metadata object that compose ignores is enough, for
  example.
- Rule text is never logged.
- Not in `settings.json`: whole-file saves race, and rules are not settings.

### Compose

For one harness the daemon builds:

1. the heading line;
2. the enabled "everywhere" rules;
3. the enabled rules of the repo whose root set intersects the room's stored identity
   (`Room.repoIdentity`).

Within a level, rules go by position, then by `id` when two positions collide. With no
rules, there is no text, not even the heading. Skein adds nothing between or around the
rules except line breaks.

The stored identity is not fixed at spawn. `room_gate` stores it asynchronously, and
`confirmSameRepo` can change it (`crates/skein-daemon/src/room_gate/CLAUDE.md`). A harness
started before the identity is stored has only the "everywhere" rules until then. Claude
Code gets the right text at its next hook fire; the opencode file is rewritten.

**The limit of P10.**

- A save is refused only when the edit makes a total larger and leaves it over the limit.
  An edit that shrinks an over-limit total is allowed.
- Enabling a rule and importing are checked the same way.
- A sync can still produce a set over the limit. Then compose takes whole rules in order
  and stops at the first that does not fit. The view says which were left out.
- The count is in UTF-16 code units, the safe reading of Claude Code's "characters".
  ASSUMED; the Claude Code issue verifies it.

### Claude Code

- Two new **synchronous** hooks in Skein's plugin bundle
  (`app/src-tauri/harness-config/claude-plugin/hooks/hooks.json`): `SessionStart` and
  `SubagentStart`. The async `SessionStart` entry that reports the session stays as it
  is.
- Each calls a new local agent-API route with what the hooks already use:
  `SKEIN_REVIEW_URL`, the room's bearer token in `SKEIN_REVIEW_TOKEN` and the
  `X-Skein-Harness` header. The route returns the ready hook JSON and the hook prints
  it.
- The bundle is a shared read-only app resource, so the text cannot be a file inside it.
  The daemon serves it.
- Fail open: no daemon, no token or an error means the hook prints nothing and exits 0.
  The harness starts without the rules.
- The daemon records each delivery: time, hook event, `source` and the exact text.
- The route is read-only and returns only the caller's own composed text. It is not a
  rules API (P8).
- It follows the existing "Claude Code plugin" injection switch. Injection off means no
  personal instructions, and the view says so.
- Structured mode loads the same plugin through the ACP options
  (`crates/skein-daemon/src/structured/session.rs`), so the same hooks are expected to
  run. ASSUMED, to be verified.
- The post-exit shell gets the plugin through `CLAUDE_CODE_PLUGIN_DIRS` (TESTED form)
  and already has the identity variables.

### opencode

- The daemon writes the composed text to a per-harness file in its data dir: owner-only,
  removed when the harness is closed, never in the worktree.
- It adds `OPENCODE_CONFIG_CONTENT` = `{"instructions":["<that file>"]}` to the
  environment of the process that serves the session: the Skein-owned `opencode serve`
  sidecar for v2 (`crates/skein-daemon/src/opencode_sidecar/`, environment from
  `pty/sidecar.rs`), the PTY process for v1.
- Inline, because Skein's `OPENCODE_CONFIG` already points at a read-only bundled file.
- `OPENCODE_CONFIG_CONTENT` becomes reserved while injecting, as `OPENCODE_CONFIG` is
  today. In `crates/skein-daemon/src/pty/env.rs` that reservation covers extra env and env
  profiles only: there a user's value is ignored and reported. A value inherited from the
  process or the login shell would be overwritten silently. It must be merged (our file
  added to its `instructions`) or reported.
- An outer Skein's value must not reach an inner harness, or with injection off the inner
  harness would read the outer one's rules file. `env.rs` already removes the outer
  `SKEIN_REVIEW_*` identity variables when there is no identity (#243), but nothing there
  removes an inherited `OPENCODE_CONFIG`-style value. So Skein must recognise a value it
  set itself and remove it, before any merge.
- It follows the existing opencode config injection switch.
- When the rules or the room's stored identity change, the daemon rewrites the files of
  running harnesses and opencode picks the edit up. That it sees a rewrite done by
  rename is ASSUMED.
- A harness with no rules still gets the entry and an empty file, so a first rule can
  reach it. How opencode treats an empty file is ASSUMED.
- The delivery record says "file written at", because Skein does not see the model read
  it.
- The post-exit shell gets the same variable. A plain `opencode` there that attaches to
  a background service is expected not to see the rules.

### Other kinds

| Kind | Why it gets nothing in v1 |
| --- | --- |
| Hermes | Its config goes through Skein's Hermes profile file; how it takes instruction text is not researched |
| Plain shell, gh-copilot stub | No agent Skein can instruct |
| `remote` (ssh and tmux) | The tool runs on another machine; Skein controls only the local ssh process's environment |
| `files`, `design` | No agent |

### When a change takes effect

| Tool | A running harness sees an edit |
| --- | --- |
| Claude Code | At the next `SessionStart` fire: new session, resume, compaction, and `/clear` (READ). Subagents at their next start |
| opencode | On a following turn |

In Claude Code the new text is appended beside the old, so a deleted rule stays in that
conversation until a new session. If every rule is removed, nothing is added and the old
text stays.

### The per-harness view: "Instructions given"

- The exact text, including the heading.
- Time and cause of each delivery.
- A stale mark when the last delivery is older than the last edit.
- Rules left out because of the limit.
- For a kind without support, or with injection off, one plain sentence.

Delivery records live in the daemon's sqlite, per harness: the last few deliveries,
removed with the harness. They hold the rule text, so they are left out of the database
snapshots (`SNAPSHOT_EXCLUDED`), and like other room-keyed tables they are swept with
the room.

### The editor

An app-level Settings page, "Personal instructions":

- Two lists: everywhere, and this repo (the repo of the current room), with a way to see
  the rules of other repos.
- The heading line, shown read-only.
- The counter, warning and refusal of P10, and the "keep lines short" hint.
- Enable, disable and reorder per rule.
- Export and import (P13).

### Sync

```mermaid
sequenceDiagram
    participant App
    participant Local as Local daemon
    participant Yes as Host with consent
    participant No as Host without consent
    App->>Local: 1. save the user's edit
    Yes-->>App: 2. rows on the host
    App->>Yes: 3. send the user's edits
    App->>App: 4. show the host's changes
    App->>Local: 5. store accepted changes
    App->>Yes: 6. overwrite rejected changes
    Note over App,No: 7. nothing is sent, no rules are read
```

Figure 2: the app sends the user's edits out on its own and takes a host's changes only
on a yes. Renders "Sync" below; the text is authoritative.

1. An edit always goes to the local daemon first.
2. When the app connects to a host with consent, and after each edit, it reads the host's
   rows and compares them with the local ones.
3. It sends the user's own edits: rows where the host still holds the agreed version
   (below), and new rules the host has never had. This needs no yes.
4. Anything else that differs is a change from the host: a new rule, another text, toggle
   or position, or a deletion. The app shows "this host has N changes".
5. Accepted changes are stored in the local daemon, and from there go to the other hosts.
6. The app overwrites each rejected change on the host with the local version. A rejected
   new rule gets a tombstone there.
7. A host without consent gets nothing.

**Authority.** The local daemon of the app is the user's reference copy. Outgoing is
automatic, incoming is reviewed. Every daemon still holds its own copy and uses it when a
harness starts, so a headless host needs no app at spawn. It also means that a change the
user has not accepted, planted or not, applies to harnesses on that host until rejected.

**How a change is told from a stale copy.** The app remembers, per host and per rule, the
**agreed version**: the last content both sides had. It is set when the app sends a row,
when the user accepts a host row, when a rejection overwrites a host row, and when the app
sees host and local equal. Content is text, level, `enabled`, position and deleted. Only a
tombstone means deleted. Time is not compared, so a host's clock decides nothing.

| Compared with the agreed version | Meaning | What the app does |
| --- | --- | --- |
| Host equals it, local differs | The user's own edit | Sends it |
| Local equals it, host differs | A change from the host | Review |
| Both differ, and differ from each other | Conflict | Review, both shown |
| No agreed version, and the two differ | Unknown origin | Review |

A host has **never had** a rule when it holds no row and no tombstone for it. The app then
drops any agreed version and simply sends the rule, subject to consent. A host tombstone
with no agreed version is not "never had": it is reviewed, so no deletion is undone
unseen.

- The Mac accepts version A from the host, then edits it to B. The host still holds A, the
  agreed version, so B is the Mac's own edit and is sent.
- Windows sends A; the Mac disables the rule (B); Windows accepts B, which is now agreed
  there. The Mac enables it again (A) and sends. Windows has B, equal to the agreed
  version, and the host differs, so A is reviewed and nothing is overwritten silently.

**A rejected new rule** leaves a tombstone on the host and in the local daemon. The app
that sent the rule sees an incoming deletion and reviews it like any other host change:
accept deletes it locally too, reject restores it on the host. Two desktops that disagree
this way are asked once per round, not on every connect, because the agreed version moves
each time.

**Offline edits.** If two machines edit different rules, both survive once accepted. If
they edit the same rule, the app shows both versions and their times, and the user picks.

**The consent question** is asked when the app first has rules to send, and also when a
host holds rules the app's daemon lacks (P14). So a new computer can pull its rules,
through the review above. Before a yes the app asks the host only for its rule ids.

**Two desktops** sync through a host both apps have paired (P18). Nothing here is built.

**A Windows host** is not supported yet. Windows is a client only
([remote-mode.md](remote-mode.md)). D8 in [skeind-p3-design.md](skeind-p3-design.md) left
a Windows host as a later issue, and #1204 tracks it (Stefan, 2026-12-31). This design
does not depend on it. A Windows host would still be a service separate from the Windows
app's own daemon, so P18 holds either way.

**An unlinked machine** (no app holding the rules ever connects to it) gets nothing.
Export and import is the manual route.

**Daemons linked to each other** but never visited by the same app do not sync (cost of
P5). A daemon link cannot reach the rules at all: a `peer` origin may call only the
`peer` group.

**Someone else's host** (P17). Consent is enforced in the app, which never sends to a host
without a yes. From [remote-mode.md](remote-mode.md): a device token is a full login on
the host. So whoever controls it can read all rules stored there and their repo labels.
Shared hosts are not supported: the store is one per daemon while consent is per app.

**Switching a host off** does one of two things, both best effort.

| Action | What it clears on the host |
| --- | --- |
| Stop (always) | The daemon stops composing: hooks return nothing and the per-harness opencode files of running harnesses are emptied. Rule rows and delivery records stay |
| Delete (offered) | Also rule rows, delivery records, the per-harness opencode files, and the rows in `skein.db.bak` and `.bak.1` |

- The files matter because opencode keeps reading them until they are removed. How it
  treats a missing file is ASSUMED.
- The database rule is that a restored `.bak` must not bring back what was withdrawn
  (`crates/skein-daemon/src/db/CLAUDE.md`), so delete has to reach the snapshots.
- Delete writes no tombstones: an emptied host looks like a new one, not like deletions, so
  nothing is deleted elsewhere.
- Neither clears the harness tools' own transcripts and session stores, which hold the
  text already given.
- A host that cannot be reached keeps using its copy until the app reaches it. The app
  repeats the stop on each connection.
- What was stored may already have been read.

### Wire

- A new request group: list rule ids, list rules, apply rows, stop using or delete the
  copy, read a harness's delivery record. Plus an event when rules change.
- "Apply rows" merges per row inside the daemon. The app sends only the user's own edits,
  accepted changes and rejections, each with the content it expects the daemon to hold
  now. The daemon applies the row if its current row still equals that, whatever the edit
  times; otherwise it reports a conflict and the app reads again. It never replaces the
  whole set: that would lose edits made between the read and the write.
- A new group changes the wire form, so `PROTO_VERSION` is bumped
  (`crates/skein-proto/src/lib.rs`, 18 today). v0.5.27 carries 18, so this cannot join
  it. It could join a newer number that no release has carried.
- A bump strands paired hosts until each runs `skeind update`, and the release notes
  must say so ([remote-mode.md](remote-mode.md), "Release-notes rule").
- The group needs dispatch arms, a remote-scope claim and a peer-scope placement
  (`crates/skein-daemon/src/dispatch/CLAUDE.md`). A remote origin is allowed, as for the
  settings requests, which `dispatch/remote_scope/claims.rs` leaves unrestricted. A peer
  is refused.
- Rejected: carrying rules inside the existing settings save to avoid a bump.

### Never in the repo

Claude Code text travels in hook output and lands only in Claude's own transcript,
outside the repo. The opencode file is in Skein's data dir. Skein cannot stop an agent
from quoting a rule into a commit message or a file.

### Where a learnings inbox would connect

Out of scope, described only. A later agent-API verb could store a **proposal** in a
separate list, never an active rule. Accepting it in the UI creates a rule through the
same path as typing it. The proposal format is being settled elsewhere and is
deliberately not designed here. The standing-decisions design sets its own precedence
among its lines; that does not change P6: Skein adds no precedence text.

## Not in v1

Folder-scoped rules, sync over a daemon link, direct desktop-to-desktop sync, Hermes,
remote ssh, an editable heading, agent proposals, and separate stores per person on a
shared host.

## Proposed split into implementation issues

Proposed, not filed.

1. **Store, compose and limit.** The rule table, composing for a harness, the size
   limit, the request group and the `PROTO_VERSION` consequence. Depends on nothing.
2. **Editor page**, local daemon only: the lists, the heading shown, the counter and
   limit, the short-lines hint. Depends on 1.
3. **Claude Code delivery**: the two hooks, the route and the delivery records. Starts
   with the live checks not yet done: obeying behavioural rules with the heading, the
   TUI, structured mode, automatic compaction, Windows. Depends on 1.
4. **opencode delivery**: the per-harness file and `OPENCODE_CONFIG_CONTENT`. Starts
   with live checks for v1.x, the TUI, a missing or empty file, a rewrite by rename and
   the post-exit shell with a background service. Depends on 1.
5. **"Instructions given" view**: deliveries, the stale mark and the text for kinds
   without support. Depends on 3 and 4.
6. **Sync**: sending, the incoming review, per-host consent with its warning, and the
   switch on the host card with stop and delete. Depends on 1 and 2.
7. **Export and import** as markdown, including the file format. Depends on 1 and 2.

Later, each starting with research: Hermes; remote ssh; folder rules; daemon-link sync;
direct desktop-to-desktop sync; the inbox connection.

## Proposed decisions not put to the user

These stay proposals. The implementation issue that builds each part confirms it with
Stefan then.

| Proposal | Main alternative |
| --- | --- |
| Heading wording "Personal instructions from the user:" (P7 fixes only that there is one line) | Other wording |
| Editor is an app-level Settings page with enable, disable and reorder per rule | A pane in the room |
| One edit time per rule, shown in the review; it picks no winner, the user does. A time in the future is clamped | Per-rule version counters |
| Compose order: everywhere rules first, then repo rules | Repo rules first |
| Any paired remote device may write rules on a host | Only chosen devices may |
| A stale host copy is told from a changed one by the agreed version, kept per host and rule: the last content both sides had | Compare edit times only |
| A rejected change is overwritten on the host (a new rule gets a tombstone); an undecided one stays | Leave the host's copy alone |
| Switching a host off stops it using its copy; deleting is offered | Switching off always deletes the copy |
| Delete also removes the rows from the `.bak` snapshots | Leave the rule table out of snapshots |
| The last few deliveries are kept per harness, removed with it | Only the latest, in memory |
| Over the limit after a merge: whole rules in order, stop at the first that does not fit | Add nothing until the user trims |
| The limit counts UTF-16 code units | Count Unicode characters |
| The existing per-tool injection switches also govern personal instructions | A switch of their own |
| Claude hooks fail open | Warn in the harness when the fetch fails |
| opencode gets `OPENCODE_CONFIG_CONTENT`, reserved while injecting | A generated per-harness copy of the bundled config with an `instructions` key, named by `OPENCODE_CONFIG` |
| An inherited `OPENCODE_CONFIG_CONTENT` is merged with ours or reported | Overwrite it and show that in the view |
| opencode with no rules gets an empty file | No entry; a first rule arrives at the next start |
