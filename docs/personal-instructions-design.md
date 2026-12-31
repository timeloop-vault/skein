# Personal instructions: the user's own rules, added to harnesses

Status: design, nothing built. P1 to P18 below were decided by Stefan on 2026-12-31. The
points under "Proposed decisions not put to the user" are proposals.

Wording and later choices (2026-12-31): this doc now fits
[skeind-one-per-machine-design.md](skeind-one-per-machine-design.md), also not built.
Its O-numbers are cited below. "Computer" is what this doc earlier called "host" (O14);
original decision text keeps "host". "Another computer" is one whose skeind this app has
paired, which requires that it accepts connections (O8). The "local" daemon is the skeind
on the app's own computer. Two further choices were made by Stefan on 2026-12-31: what a
rule arriving from another computer does, and what switching a computer off does (both
under "Sync").

Issue: none yet. Related: [agent-api.md](agent-api.md) (how Skein injects into a
harness), [remote-mode.md](remote-mode.md) (paired computers and their security model).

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

**Changed 2026-12-31 (one skeind per machine, O16):** two computers sync directly when
the app on one has paired the other (P18). The rest of the cost holds. Reason: each
computer has one skeind, which its own app and a paired computer's app both reach.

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

**Changed 2026-12-31 (one skeind per machine, O16):** each computer has one daemon and
one rule store. Its own app uses that store, and so does the app of any computer that
has paired it. So two desktops sync directly once one pairing exists and the paired one
accepts connections. Daemons that no single app connects to still do not sync. Reason: a
desktop's daemon can now accept connections (O8).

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

**Changed 2026-12-31 (one skeind per machine, O16):** a change made that way on a
computer goes out like an edit of the user's to the computers its app may send to. There
it is used at once and marked as arrived, and is not passed further without a yes (see
"Sync"). An app that reads the changed computer still reviews the change first (P16). So
an agent on a computer whose app has paired another can get a rule used on that other
computer without a yes. Reason: every computer can now have an app that sends from it.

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

**Changed 2026-12-31 (one skeind per machine, O16):** file export is the way to reach a
computer when no app's pairing leads to it: neither of two computers accepts connections
and there is no third that both apps have paired (P18). An import is made by a local
client, so it gets no arrived mark. Reason: two desktops can now sync directly.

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

**Changed 2026-12-31 (one skeind per machine, O16):** consent is asked once per other
computer and per app. The local daemon is the one on the app's own computer. A computer
switched off is no longer sent to or read from, but it keeps its rules and its harnesses
keep using them (Stefan, 2026-12-31). Deleting them there is a separate action. Reason:
that store is now the computer's own rules, not a copy kept for this app.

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

**Changed 2026-12-31 (one skeind per machine, O16):** the policy holds for what an app
reads from another computer: own edits go out on their own, incoming changes are
reviewed. What an app sends is now written into the other computer's own store. It is
used there at once, marked as arrived, and that computer's app does not pass it on until
the user says yes there (Stefan, 2026-12-31). Reason: the policy no longer follows from
a split between host and desktop daemon. It stands on P8 and on this decision's intent:
a planted rule must not spread by itself.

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

**Changed 2026-12-31 (one skeind per machine, O16):** rules are for computers and
accounts that only the user uses. There is one skeind per operating system account (O1),
so two people with their own accounts have their own stores. People who share one
account are the unsupported case. The warning is shown in the once-per-computer prompt.
Reason: the store belongs to an account's skeind, not to a host service.

### P18. Two desktops sync through a shared host

**Decision.** Two desktops never sync directly. They stay in step through a host that both
apps have paired. The operating system is not the real limit: a host is a separate skeind
service with its own data folder ([skeind-host.md](skeind-host.md)), and a desktop app
starts its own daemon without a listener
([skeind-p3-design.md](skeind-p3-design.md)). So on any OS the app reaches only its own
daemon and the hosts it pairs.

**Changed 2026-12-31 (one skeind per machine, O16):** two computers sync directly when
the app on one of them has paired the other's skeind. One pairing in one direction is
enough: that app sends its own edits and reviews the other's. A third computer is needed
only when neither accepts connections, and both apps then pair the third. With none,
export and import. A desktop paired this way is reached in the same store its own app
uses, so its rooms get the rules. Reason: each computer has one skeind, and it can
accept connections (O8).

So the rest of this decision changes as follows. "Two desktops never sync directly", the
rejection of direct desktop-to-desktop sync and the cost about desktop B's separate host
service no longer hold. "No automatic sync" applies only when neither computer accepts
connections and there is no third. Daemons still never send rules to each other.

The example below is now the case with a third computer (neither desktop accepts
connections). Example, with a Windows desktop, a Mac laptop and one Linux host that both
apps have paired and allowed:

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
| arrived | the row came from another computer and is not confirmed here (see "Sync"). While set, the row also keeps the last content confirmed here, or that there was none |
| declined | the arrived content last rejected here, if any (see "Sync") |

- The table is part of the database snapshots: it is user content
  (`crates/skein-daemon/src/db/CLAUDE.md`).
- A tombstone keeps the id and time and drops the text. A tombstone marked as arrived
  still keeps the last confirmed content until the mark is cleared, and one left by a
  rejection keeps the declined content until it is forgotten.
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

An app-level Settings page, "Personal instructions". It edits the rules of this computer's
own skeind:

- Two lists: everywhere, and this repo (the repo of the current room), with a way to see
  the rules of other repos.
- The heading line, shown read-only.
- The counter, warning and refusal of P10, and the "keep lines short" hint.
- Enable, disable and reorder per rule.
- Rules marked as arrived are shown as such, with Accept and Reject.
- Export and import (P13).

### Sync

Changed 2026-12-31 for one skeind per machine: two computers sync directly, what arrives is
marked, and switching a computer off only stops syncing. Nothing here is built.

Each computer has one skeind with one rule store. Its own app uses that store, and so does
the app of any computer that has paired it. An app syncs between its local skeind and each
other computer it has paired.

```mermaid
sequenceDiagram
    participant AppA as App on A
    participant A as skeind A
    participant B as skeind B
    participant AppB as App on B
    participant C as skeind C
    AppA->>A: 1. save the user's edit
    B-->>AppA: 2. rows on B
    AppA->>B: 3. send the user's edits
    Note over B: 4. used at once, marked as arrived
    AppA->>AppA: 5. show B's changes
    AppA->>A: 6. store accepted changes
    AppA->>B: 7. overwrite rejected changes
    AppB->>B: 8. accept the arrived rule
    AppB->>C: 9. pass it on
```

Figure 2: two computers sync directly. A's app has paired B, and B's app has paired C.
Renders "Sync" below; the text is authoritative.

1. An edit always goes to the local skeind first.
2. When the app connects to a computer with consent, and after each edit, it reads that
   computer's rows and compares them with the local ones.
3. It sends the user's own edits: rows where the other computer still holds the agreed
   version (below), and new rules it has never had. This needs no yes. A rule
   marked as arrived in the local store is left out: it is neither sent nor reviewed until
   the user has accepted or rejected it here.
4. B uses what arrived at once, and marks it.
5. Anything else that differs is a change from the other computer: a new rule, another
   text, toggle or position, or a deletion. The app shows "this computer has N changes".
6. Accepted changes are stored in the local skeind, and from there go to the other
   computers.
7. The app overwrites each rejected change on the other computer with the local version. A
   rejected new rule gets a tombstone there.
8. On B the user accepts or rejects the arrived rule.
9. Only after a yes does B's app pass it on, here to C.

A computer without consent gets nothing.

```mermaid
flowchart LR
    subgraph laptop ["Laptop"]
        la["App"] --> ls["skeind and its one store"]
    end
    subgraph desktop ["Desktop, accepts connections"]
        da["App"] --> ds["skeind and its one store"]
    end
    subgraph server ["Server without the app, accepts connections"]
        ss["skeind and its one store"]
    end
    la -- "(1) sends own edits" --> ds
    da -- "(2) sends on after a yes" --> ss
    la -- "(3) sends own edits" --> ss
```

Figure 3: three computers, each with one skeind and one store, and which app sends where.
Renders "Sync" and P18; the text is authoritative.

1. The laptop's app has paired the desktop. It sends the user's edits there and reviews the
   desktop's changes.
2. The desktop's app has paired the server. A rule that arrived from the laptop goes there
   only after a yes on the desktop. The desktop's own edits need none.
3. The laptop's app has also paired the server, and does the same with it as with the
   desktop.

The laptop needs no accept setting: nothing connects to it. If neither the laptop nor the
desktop accepted connections, both apps would pair the server and meet there.

**A rule that arrives** (Stefan, 2026-12-31). A rule that arrives in a skeind from another
computer is used there at once. It is marked as arrived, and that computer's app does not
pass it on to further computers until the user says yes there. Reason: a planted rule must
not spread by itself (the intent of P8 and P16).

Rejected:

- Passing it on as the user's own edit.
- Letting it do nothing until accepted there. A computer without the app has nowhere to
  accept.

How the mark works (proposals, not put to the user):

- skeind sets the mark from the connection's origin (a remote device), never from what the
  client claims.
- Only a local client can clear it, with one exception below: by accepting the rule in the
  app there, or by editing its text there. Switching a marked rule on or off, or moving
  it, keeps the mark, because that does not confirm the text.
- Reject restores the last content confirmed on that computer. A new rule gets a
  tombstone. So skeind keeps that content while the mark stands, also across several
  arrivals. The sending app then sees the restored content as an incoming change and
  reviews it.
- A rejection stays on the computer where it was made. The row remembers the declined
  content. While another computer holds exactly that content, this computer's app neither
  sends to it nor asks about it, and the two differ. A toggle or a move here does not
  change that. If the other computer's content changes, it is reviewed as usual.
- skeind forgets the declined content when the user edits the rule's text or deletes the
  rule here, and when the user settles a later change to it, by accepting or rejecting.
  After such an edit the two differ, and the app shows both versions.
- A rule marked as arrived is left out of that app's sync with every other computer: not
  sent, not reviewed, not used as an overwrite. It takes part again once it is accepted or
  rejected.
- If what arrives equals the content last confirmed here, nothing is left to confirm and
  skeind clears the mark. This is the exception.
- A change the user accepts in the review of an app's own reading is written by a local
  client, so it has no mark.
- On a computer without the app the marks just stay. Nothing sends from there, and any app
  that reads from it reviews anyway.
- A process running as the user can still use the local socket (the limit stated in P8).

**Authority.** The local skeind of an app is that app's reference copy of the user's rules.
Outgoing is automatic, incoming is reviewed. The reason is P8 and P16. Every computer holds
its own store and uses it when a harness starts, so a computer without the app needs none
at spawn. It also means that a change the user has not confirmed, planted or not, applies
to harnesses on that computer until rejected.

**How a change is told from a stale copy.** The app remembers, per other computer and per
rule, the **agreed version**: the last content both sides had. It is set when the app sends
a row, when the user accepts the other computer's row, when a rejection overwrites it, and
when the app sees the two equal. Content is text, level, `enabled`, position and deleted.
The arrived mark is not content. Only a tombstone means deleted. Time is not compared, so
another computer's clock decides nothing.

| Compared with the agreed version | Meaning | What the app does |
| --- | --- | --- |
| Theirs equals it, local differs | The user's own edit | Sends it |
| Local equals it, theirs differs | A change from the other computer | Review |
| Both differ, and differ from each other | Conflict | Review, both shown |
| No agreed version, and the two differ | Unknown origin | Review |

Two cases come before the table. A rule marked as arrived here is skipped. A rule whose
content on the other computer is what was declined here is skipped while skeind
remembers it.

A computer has **never had** a rule when it holds no row and no tombstone for it. The app
then drops any agreed version. A rule the other computer has never had is sent, subject to
consent and the mark. A rule the local skeind has never had is reviewed like any new rule.
A missing row without a tombstone is never sent as a deletion, on either side. A tombstone
with no agreed version is not "never had": it is reviewed, so no deletion is undone unseen.

Two examples. The Windows desktop's app has paired the Mac. Windows cannot accept
connections yet (below), so the pairing goes this way.

- The Windows app accepts version A from the Mac, then the user edits it to B on Windows.
  The Mac still holds A, the agreed version, so B is Windows's own edit and is sent. The
  Mac uses B at once, marked, and its app passes it on only after a yes there.
- Windows sends A. The user disables the rule on the Mac (B). Windows accepts B, which is
  now agreed. The user enables it again on the Mac (A). The Mac's app has paired nothing,
  so it sends nothing. The Windows app finds its own B equal to the agreed version and the
  Mac differing, so A is reviewed and nothing is overwritten silently.

**A new rule rejected in an app's review** leaves a tombstone on the other computer and in
the local skeind. The app that sent the rule sees an incoming deletion and reviews it like any other change:
accept deletes it locally too, reject restores it on the other computer. Two computers that
disagree this way are asked once per round, not on every connect, because the agreed
version moves each time.

**Offline edits.** If two computers edit different rules, both survive once accepted. If
they edit the same rule, the app shows both versions and their times, and the user picks.

**The consent question** is asked per other computer and per app (P14), when the app first
has rules to send, and also when the other computer holds rules the local skeind lacks. So
a new computer can pull its rules, through the review above. Before a yes the app asks only
for rule ids. A yes in one app says nothing about another app's.

**A Windows computer** gets skeind like any computer, but skeind refuses to accept
connections there until the Windows gaps are fixed (O8, O12, #1209). Until then a Windows
computer syncs by its own app pairing others.

**A computer no pairing leads to** gets nothing. Export and import is the manual route.

**Daemons linked to each other** but never visited by the same app do not sync (cost of
P5). A daemon link cannot reach the rules at all: a `peer` origin may call only the
`peer` group.

**Someone else's computer** (P17). Consent is enforced in the app, which never sends to a
computer without a yes. From [remote-mode.md](remote-mode.md): a device token is a full
login as the daemon's user. So whoever controls that computer or account can read all rules
stored there and their repo labels. A shared account is not supported: the store is one per
skeind while consent is per app.

**Switching a computer off** (Stefan, 2026-12-31) is the switch on its card. It only stops
syncing: this app sends nothing to that computer and reads nothing from it. The computer
keeps its rules and its harnesses keep using them, because that store is the computer's
own.

Rejected: also stopping their use there; asking each time. Cost: a computer the user no
longer trusts keeps using and holding the rules until they are deleted there.

The switch is per app. If the other computer's app has paired this one and has sync on,
rules still move from that side. To stop syncing between the two, switch off on both.

**Delete the rules there** is a separate action, offered when switching off. It warns that
it empties that computer's own rules.

- It clears rule rows, delivery records, the per-harness opencode files, and the rows in
  `skein.db.bak` and `.bak.1`. The files matter because opencode keeps reading them until
  they are removed. How it treats a missing file is ASSUMED.
- The database rule is that a restored `.bak` must not bring back what was withdrawn
  (`crates/skein-daemon/src/db/CLAUDE.md`), so delete has to reach the snapshots.
- It writes no tombstones, and a missing row without a tombstone is never sent as a
  deletion. So nothing is deleted elsewhere.
- A computer that still syncs with the emptied one fills it again. If the emptied
  computer's own app has paired others, it shows their rules as new, and rejecting them
  there deletes them on those computers (step 7). The warning says so.
- It is best effort while the computer cannot be reached. The app repeats a requested
  delete at the next connection until it is done once, and never after that. Switching the
  computer on again cancels a delete not yet done.
- It does not clear the harness tools' own transcripts and session stores, which hold the
  text already given. What was stored may already have been read.

**Not settled.** If this ships before the merge of two installs on one computer (O7,
#1213), that merge must also say what happens to two rule stores.

### Wire

- A new request group: list rule ids, list rules (with the arrived mark and the
  declined content), apply rows, accept or reject arrived rules, delete the rules, read a
  harness's delivery record. Plus an event when rules change.
- "Apply rows" merges per row inside the daemon. The app sends only the user's own edits,
  accepted changes and rejections, each with the content it expects the daemon to hold
  now. The daemon applies the row if its current row still equals that, whatever the edit
  times; otherwise it reports a conflict and the app reads again. It never replaces the
  whole set: that would lose edits made between the read and the write. A row applied for
  a remote origin is marked as arrived.
- A new group changes the wire form, so `PROTO_VERSION` is bumped
  (`crates/skein-proto/src/lib.rs`, 18 today). v0.5.27 carries 18, so this cannot join
  it. It could join a newer number that no release has carried.
- A bump strands paired computers until they run the same version: through the app's
  update, or `skeind update` on a computer without the app (O6). The release notes must say
  so ([remote-mode.md](remote-mode.md), "Release-notes rule").
- The group needs dispatch arms, a remote-scope claim and a peer-scope placement
  (`crates/skein-daemon/src/dispatch/CLAUDE.md`). A remote origin is allowed, as for the
  settings requests, which `dispatch/remote_scope/claims.rs` leaves unrestricted, except
  accept and reject of arrived rules, which are refused `local_only`. A peer is refused.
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

Folder-scoped rules, sync over a daemon link, Hermes, remote ssh, an editable heading,
agent proposals, and separate stores for people who share one operating system account.

## Proposed split into implementation issues

Proposed, not filed.

1. **Store, compose and limit.** The rule table with the arrived mark, the kept
   and the declined content, composing for a harness, the size limit, the request group (marking what a
   remote origin writes) and the `PROTO_VERSION` consequence. Depends on nothing.
2. **Editor page**, this computer's rules only: the lists, the heading shown, the counter and
   limit, the short-lines hint. Depends on 1.
3. **Claude Code delivery**: the two hooks, the route and the delivery records. Starts
   with the live checks not yet done: obeying behavioural rules with the heading, the
   TUI, structured mode, automatic compaction, Windows. Depends on 1.
4. **opencode delivery**: the per-harness file and `OPENCODE_CONFIG_CONTENT`. Starts
   with live checks for v1.x, the TUI, a missing or empty file, a rewrite by rename and
   the post-exit shell with a background service. Depends on 1.
5. **"Instructions given" view**: deliveries, the stale mark and the text for kinds
   without support. Depends on 3 and 4.
6. **Sync**: sending, the incoming review, consent per other computer with its warning,
   the switch on the computer's card (stops syncing only), "Delete the rules there", and the
   arrived mark: accept, reject and not passing on. Depends on 1 and 2. A desktop can be
   paired only once the accept-connections steps (#1208, #1210) are built.
7. **Export and import** as markdown, including the file format. Depends on 1 and 2.

Later, each starting with research: Hermes; remote ssh; folder rules; daemon-link sync; the
inbox connection.

## Proposed decisions not put to the user

These stay proposals. The implementation issue that builds each part confirms it with
Stefan then.

| Proposal | Main alternative |
| --- | --- |
| Heading wording "Personal instructions from the user:" (P7 fixes only that there is one line) | Other wording |
| Editor is an app-level Settings page with enable, disable and reorder per rule | A pane in the room |
| One edit time per rule, shown in the review; it picks no winner, the user does. A time in the future is clamped | Per-rule version counters |
| Compose order: everywhere rules first, then repo rules | Repo rules first |
| Any paired remote device may write rules on a computer; what it writes is marked as arrived | Only chosen devices may |
| skeind sets the mark from the connection's origin | The client says so |
| Only a local client clears the mark, by accepting the rule or editing its text; a toggle or a move keeps it | The sending app may clear it; any edit clears it |
| A rejected arrival stays local: the declined content is remembered, and the two computers differ until the rule's text is edited or deleted here, or a later change to it is settled | Send the restored content back to the sender |
| An arrival equal to the last confirmed content clears the mark | Keep the mark until accepted |
| Reject restores the last content confirmed on that computer (a new rule gets a tombstone), kept across several arrivals | Reject always deletes the rule |
| A marked rule is left out of its app's sync, sending and review both, until settled | Send the confirmed content while the mark stands |
| A change accepted in an app's review is a local write and has no mark; marks on a computer without the app stay | Mark it too; expire marks |
| A stale copy is told from a changed one by the agreed version, kept per other computer and rule: the last content both sides had | Compare edit times only |
| A rejected change is overwritten on the other computer (a new rule gets a tombstone); an undecided one stays | Leave the other computer's rules alone |
| "Delete the rules there" is offered when switching a computer off | Offer it at any time |
| Switching a computer on again cancels a delete not yet done | Do the delete first |
| Delete also removes the rows from the `.bak` snapshots | Leave the rule table out of snapshots |
| The last few deliveries are kept per harness, removed with it | Only the latest, in memory |
| Over the limit after a merge: whole rules in order, stop at the first that does not fit | Add nothing until the user trims |
| The limit counts UTF-16 code units | Count Unicode characters |
| The existing per-tool injection switches also govern personal instructions | A switch of their own |
| Claude hooks fail open | Warn in the harness when the fetch fails |
| opencode gets `OPENCODE_CONFIG_CONTENT`, reserved while injecting | A generated per-harness copy of the bundled config with an `instructions` key, named by `OPENCODE_CONFIG` |
| An inherited `OPENCODE_CONFIG_CONTENT` is merged with ours or reported | Overwrite it and show that in the view |
| opencode with no rules gets an empty file | No entry; a first rule arrives at the next start |
