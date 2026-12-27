# CLAUDE.md

Skein is a prototype IDE for driving AI coding agents, built around the design in
`docs/design/`. A **room** (top-level tab) is a task backed by its own git worktree;
each room owns N **harnesses**, all sharing that worktree. Most harness kinds are CLIs
in real PTYs: Claude Code, opencode, Hermes, a stub gh-copilot, a plain shell, and a
`remote` ssh + tmux kind. `files` (#184, browses and edits the worktree) and `design`
(HTML preview) are **non-PTY**, which is why `HARNESS_KINDS` (`app/src/data.tsx`)
carries a capability model (`pty` / `resume` / `notify` / `agents` / ...) instead of
assuming a terminal. "Session" in Skein vocabulary means only one thing: the harness
tool's own conversation id (`Harness.sessionId`), used to resume conversations across
restarts.

Skein is daily-driven on macOS and Windows via auto-updating releases. The
original 8-chapter build plan is complete.

This file holds only what every session needs. Folders have their own `CLAUDE.md`:
**read it before changing an area** (see "Where new details go").

## Where the work is

GitHub issues are the only backlog; this file does not restate their status. The order
of attack is `gh issue list --label priority-high`; parked ideas live in
`docs/backlog.md`; design decisions for the review surface are recorded on epic #52.
`docs/audit-2026-07-03.md` section 5 is a historical snapshot, not a roadmap. The
"Skein roadmap" project board (https://github.com/orgs/timeloop-vault/projects/4)
shows the same issues by track and status; its Priority field mirrors the label, which
stays the order of attack.

## Standing decisions

No issue body will tell you these.

- **Skein performs no git mutations.** It does not commit, merge, push or open pull
  requests (D9 on #52, corrected 2026-09-09 after #229 shipped and was reverted). The
  reviewer's sign-off is the one fact Skein owns; the agent lands branches by reading
  `.claude/skills/pr-workflow`. A tested git-CLI write layer survives unshipped in
  `2bcae5a` (tag `archive/214-land-actions`): lift it, don't rewrite it, if an issue
  ever needs writes.
- **Reviews happen after the fact, against git.** The review unit is committed work on
  the room's branch, so the branch and commit scopes stay git-only and nothing needs to
  cover gitignored paths. The pending scope is the exception: its baseline discovery
  runs off a per-room filesystem watcher (#221), so it also works in a non-git room,
  which has no `git status` catch-up for changes made while Skein was closed and only
  ever discovers from live watcher ticks.

## Stack

- **Tauri v2** desktop shell (Rust, edition 2024). Plugins: updater, dialog,
  clipboard-manager, opener, global-shortcut, notifications (skipped in macOS debug
  builds: its Swift bridge needs a real .app bundle), single-instance + deep-link
  (#255, registered first; a second launch forwards its path and exits).
- **React + strict TypeScript** UI (Vite); xterm.js terminals, react-virtuoso feed,
  CodeMirror 6 file editor (#185).
- **Rust workspace** under `crates/`, plus `app/src-tauri`, which is deliberately
  **excluded** from the workspace.
- **Three processes (#800):** the Tauri app `skein-app` (webview and OS shell), the
  daemon `skeind` (rooms, PTYs, phase, the agent API: axum on localhost, #213) and the
  tray helper `skein-tray`. The app reaches skeind over a local socket (owner-only named
  pipe on Windows, Unix socket elsewhere); there is no embedded mode and no fallback.
  It can also hold connections to remote skeind daemons over TLS + WebSocket (#585,
  one supervisor per daemon; `docs/remote-mode.md`).
- **Biome** (frontend lint + format), **clippy pedantic** `-D warnings` (Rust).

## Folder map

Each folder below has a `CLAUDE.md` with its details, and so do many of its subfolders.

| Folder | What it is |
| --- | --- |
| `app/src/` | React UI: draws what skeind reports, sends commands back |
| `app/src-tauri/` | Tauri shell: webview host, OS integration, daemon links |
| `crates/skein-daemon/` | The Tauri-free server side; `skeind` runs it |
| `crates/skeind/` | The daemon binary and its CLI (`pair`, `devices`, `update`) |
| `crates/skein-proto/` | Wire types and `PROTO_VERSION`; persisted Room/Harness records |
| `crates/skein-client/` | Client side of the socket and of remote TLS; no daemon dependency |
| `crates/skein-harness/` | Reader for the harnesses' own stores, model pricing |
| `crates/skein-git/` | libgit2 wrapper, reads plus worktree add/remove |
| `crates/skein-review/` | Pure review model: hunks, accept/reject, comment anchoring |
| `crates/skein-tray/` | Tray icon helper |
| `crates/skein-pipe/` | Owner-only Windows named pipe and files |
| `crates/skein-procprio/` | Harness process priority and process-tree kill |
| `crates/skein-sysload/` | System CPU and disk load for perf logs |
| `crates/skein-webshot/` | PNG capture of a webview rectangle |
| `crates/skein-winnotify/` | Windows toasts and click activation |
| `docs/` | Design docs, user guides, records; its `CLAUDE.md` says what is current |

Without a `CLAUDE.md`:

- `scripts/local-bundle.sh`: macOS bundled-.app smoke test (release identifier, see
  "Running it"). `scripts/package-host.sh`: the skeind host tarball (#993);
  `packaging/skeind-host/` holds the systemd and launchd templates shipped in it.
- `scripts/windows-check.sh`: the full gate on a Windows machine over ssh, for main or
  an unpushed branch (`docs/windows-check.md`).
- `.claude/skills/`: `git-workflow`, `pr-workflow`, `release-workflow`,
  `worktree-sweep`.
- `.githooks/pre-commit`: the de facto gate (see Conventions).
- `.github/workflows/`: `ci.yml` (manual trigger only), `release.yml` (published
  release: 3-OS matrix, host tarballs, updater `latest.json`), `audit.yml` (weekly and
  manual: npm audit and cargo audit on both lockfiles, report-only, #882).

## How it fits together

Paths are under `crates/skein-daemon/src/` unless they say otherwise.

- The daemon is the authority for rooms, PTYs, phase and delivery. The webview is a
  projection: it writes rooms only through commands (`room_store/`, `app/src/`).
- Rooms persist as JSON blobs in sqlite; some fields only the daemon writes (`db/`,
  `room_store/`). Whether a room's folder is usable is the daemon's verdict (`room_gate/`).
- A view asks the daemon to ensure a harness runs and only detaches on unmount. PTYs
  die with skeind, not with the app (`harness_runner/`, `pty/`).
- Phase (`waiting`, `permission`, ...) comes from the harness tools' own events, decided
  only in the daemon (`harness_phase/`, `harness_events_claude/`).
- Every prompt or nudge typed into a harness goes through one deliverer
  (`prompt_delivery/`).
- Agents talk to skeind over an MCP/HTTP API. The per-room token is the scope; an agent
  cannot resolve a thread, sign off or destroy a room (`agent_api/`, `docs/agent-api.md`).
- The sign-off is the reviewer's, bound to the commit it approved; a later commit makes
  it stale (`review_surface/`). Baselines for the pending scope: `review/`.
- Skein injects MCP config into harnesses per session and writes nothing into the
  worktree (`harness_config/`).
- Structured mode (experimental, Claude only) has no PTY (`structured/`).
- One client may hold several daemons; keys are daemon-qualified (`app/src/`,
  `app/src-tauri/src/daemon_conn/`). Remote requests are scoped (`dispatch/`).

## Traps

- **Every cargo command runs twice.** `cargo test --workspace` (and clippy, fmt) does
  NOT reach `app/src-tauri` (#168); run it again with
  `--manifest-path app/src-tauri/Cargo.toml`. Workspace fmt needs `--all`: plain
  `cargo fmt` fails with "Failed to find targets" (#209).
- **Persisted fields:** every field added to `Room` / `Harness` after v0.2.5 MUST be
  `#[serde(default)]` or `Option`, or old rows fail to parse and are quarantined
  (#167). Add it in `crates/skein-proto/src/rooms.rs`: the struct has no catch-all, so
  a field only the frontend knows is silently dropped on save.
- **Never spawn a bare `git` in a test.** Build fixture repos with `git2`, which takes
  the path as an argument, as `review.rs`, `review_surface/signoff.rs` and
  `agent_api/review_tests.rs` in skein-daemon do. **Git exports `GIT_DIR` (and
  `GIT_INDEX_FILE`) to every hook it runs**, so a test spawned from the pre-commit hook
  inherits them and a `Command::new("git")` in a `TempDir` silently operates on *this
  repository*: `git init` re-initialises it and sets `core.bare = true` on the config
  every worktree shares (from outside the `.git` folder seems to have vanished),
  `git config` writes test identity into it, and `git commit` commits the work in
  progress onto the branch under test. All three happened on 2026-09-09. Any code that
  does spawn git, in tests or in production, must `env_remove` `GIT_DIR`,
  `GIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`,
  `GIT_ALTERNATE_OBJECT_DIRECTORIES`, `GIT_NAMESPACE` and `GIT_PREFIX` first;
  `2bcae5a` (tag `archive/214-land-actions`) has that, tested.
- **A `PROTO_VERSION` change strands paired remote hosts** until each runs
  `skeind update`, so the release notes must say so (`docs/remote-mode.md`,
  "Release-notes rule").
- **Never two Skeins on one identifier.** Single-instance forwards the second launch
  and exits, and two daemons on one `skein.db` erase each other's rooms.
- **Stop processes only by a PID you captured.** The dev exe has the release's name
  (`skein-app`), so a match by name or title can hit the user's daily driver.
- **The `0.1.0` version strings** in tauri.conf.json, package.json and Cargo.toml are
  placeholders that `release.yml` patches. Do NOT "fix" them.
- **Deleting `skein.db` alone corrupts:** a stale WAL can pair with the fresh file (see
  "Running it").
- **Unsaved Files buffers live only in memory:** every destroy path must consult
  `filesRegistry` (`app/src/`).

## Running it

    # First time:
    git config core.hooksPath .githooks
    git config blame.ignoreRevsFile .git-blame-ignore-revs
    cd app && npm install

Three build profiles (#21), each with its own bundle identifier so APP_DATA, logs and
config never bleed between them. Run the commands from `app/`:

| Profile       | Command                     | Identifier                       | Label         |
| ------------- | --------------------------- | -------------------------------- | ------------- |
| dev           | `npm run tauri:dev`         | `com.timeloop-vault.skein.dev`   | Skein (dev)   |
| local release | `npm run tauri:build:local` | `com.timeloop-vault.skein.local` | Skein (local) |
| release       | `npm run tauri build`       | `com.timeloop-vault.skein`       | Skein         |

- **dev:** debug build, hot reload, devtools.
- **local release:** optimized bundle beside the daily driver without touching its
  state. Its exe is `skein-app-local.exe` (`mainBinaryName`, #293): the NSIS installer
  refuses while *any* process with its own exe name runs, so a shared name blocked
  installing it beside the release. Release keeps `skein-app` for the updater and
  existing installs.
- **release:** what GitHub ships. Publishing a GitHub Release with a `vX.Y.Z` tag runs
  `release.yml`: macOS (Apple Silicon only), Windows, Linux, installers plus the
  updater's `latest.json`, version patched in. Builds are OS-unsigned; the in-app
  updater verifies its own minisign signature (Settings, About, Check for updates).
- `scripts/local-bundle.sh` (macOS) builds and Finder-launches a bundled .app to
  reproduce installed-app-only bugs. It uses the **release** identifier, so it shares
  the daily driver's state.

App data dirs on Windows: `%APPDATA%\<identifier>\`. To reset a profile's persisted
state, delete **every** `skein.db*` file there: `skein.db`, `skein.db-wal`,
`skein.db-shm` and the `skein.db.bak` / `.bak.1` snapshots (#167). Quitting the app
leaves skeind running by default, so stop it first.

Rust logs, daily-rotating in the profile's log dir, plus stderr: `skein.log.*` is the
app, `skeind.log.*` the daemon, where most server-side lines are. `RUST_LOG` overrides
the default `info` filter.

**Driving a dev Skein from an agent (Windows).** The recipe is
`docs/e2e-dev-driving.md` (isolated e2e profile, CDP on port 9223, the agent API from
a shell harness); macOS is not covered.

- Use the e2e config override (own identifier, port and deep-link scheme). Dev's vite
  port 1420 is `strictPort` and may belong to another worktree.
- Stop processes and pick windows only by a PID you captured (or its child chain under
  this worktree's `target\debug`), never by name or title. `skeind` and `skein-tray`
  run detached and survive the app.

## Conventions

- **Rust:** edition 2024. `unsafe_code = "forbid"`, except skein-winnotify,
  skein-webshot, skein-sysload, skein-procprio and skein-pipe, which allow it in their
  own `[lints]` table and require a `// SAFETY:` comment per block
  (`undocumented_unsafe_blocks = "deny"`). skein-daemon has its own table too but keeps
  `forbid`. Clippy pedantic warn, `-D warnings`. Tauri commands collapse `GitError` /
  `PtyError` to `String` at the boundary (they round-trip as JSON). The toolchain is
  pinned in `rust-toolchain.toml` (also the MSRV) and bumped deliberately in its own
  commit.
- **TS:** strict, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`. Biome with
  tabs and double quotes: run it from `app/` (`cd app && npx biome check .`), never
  from the repo root with a path argument.
- **File size** (epic #452). Rust: well under 1,000 lines counting in-module tests; new
  files aim for 600 or less, and a large test module moves to a sibling `tests.rs`
  (`#[cfg(test)] mod tests;`). TS/TSX: components, hooks and modules under 400 lines,
  aiming for 250; `*.test.ts` is exempt but splits by concern once large. CSS: one
  stylesheet per component or area, co-located and imported by it, plus `base.css` and
  `tokens.css`; none over 500 lines, and no global `styles.css`. A file at its limit is
  split by concern, along the questions a reader has, not by layer (`review_surface/`
  is the precedent), rather than grown. The hook warns, never blocks; files already
  over are in `.githooks/size-allowlist` with their refactor issue and warn only if
  they grow. A refactor PR deletes its entry.
- **Pre-commit hook**, in order: `npm ci` in `app/` when `node_modules` is missing or
  older than `package-lock.json` (#834, so a fresh worktree needs no manual install);
  the warn-only size check (#452); cargo fmt and clippy for both Cargo manifests; a
  warn-only cross-target clippy (installed targets only); cargo tests for both; then
  tsc, vitest and biome.
- **Tests live with the code that owns them.** `skein-git` has integration tests in
  `tests/`; the other crates test in-module; some are `cfg`-gated per OS (#202). The
  frontend has vitest (`cd app && npm test`), but coverage is thin and nearly every
  shipped regression has lived in the frontend. New suites are `src/**/*.test.ts`, node
  environment, no DOM; prefer extracting pure logic out of `App.tsx` over reaching for
  jsdom.
- **Issues drive the work.** Commit messages name the issue (`fix(#158): …`). Chapter
  and phase plan docs are history, not instructions. Read `docs/backlog.md` before
  adding to any plan; things there move to GitHub issues when they become real.
- **Branch, commit and PR conventions live in `.claude/skills/`:** `git-workflow`
  (branch names, commit subject and body, trailers, staging hazards) and `pr-workflow`
  (PR body shape, stacked PRs, the post-squash-merge rebase). Read the relevant one
  before committing or opening a PR instead of copying `git log`. Two traps they exist
  to prevent: `gh` has no `--body @-` (it silently sets the body to the literal `@-`;
  use `--body-file -` and verify), and a squash-merge orphans every stacked branch
  below it. Agents squash-merge their own PRs once the Skein sign-off covers the PR
  head and the PR is green (per `pr-workflow`). GitHub deletes the head branch on merge
  (`delete_branch_on_merge`), so agents only check it is gone and delete a remote
  branch only if it survived; the local branch and worktree stay until the
  `worktree-sweep` skill removes them.
- **Keyboard shortcuts** only via the `BINDINGS` table in `app/src/shortcuts.ts`.
  Prefer letters and digits (on a Swedish layout AltGr = Ctrl+Alt collides with
  punctuation chords) and agree bindings with Stefan before committing. User rebinding
  is not planned.

## Current state

Chapters 1-8 shipped: PTYs and worktrees, persisted rooms with archive/reopen, resume,
Live Context, notifications, Windows and Linux support, keyboard navigation,
auto-update, the `files` harness, the review surface with agent API and sign-off, and
Claude subagent awareness. Remote mode has shipped too. What is open, next and
known-weak is on GitHub (see "Where the work is"); `git log` records what landed.

## Design references

For UI conventions the design archive in `docs/design/` is the source of truth: start
with `docs/design/skein/project/Skein Prototype.html` and the chat transcript
`docs/design/skein/chats/chat1.md`.

For the right-pane **Live Context** stack (#80), authority from most to least binding:

1. Shipped code in `app/src/liveContext/` (`payload.ts`, `rows.tsx`, `toolRows.tsx`,
   `store.ts`)
2. `docs/live-context-d2-buildmap.md`: payload shapes and kind dispatch. **The #1
   trap:** the handover's row-catalogue labels (`edit`, `read`, `bash`, `todowrite`,
   ...) are NOT backend `kind` values. Real dispatch is `row.kind` (`tool_call` /
   `patch` / `plan_change` / ...) then `payload.tool`, with `payload.is_error === true`
   short-circuiting to the error row. A naive `switch(row.kind)` on handover labels
   matches nothing.
3. `docs/live-context-handover.md`: design and UX intent, row treatments
4. `docs/live-context-design-brief.md` (rationale) and `docs/live-context-recon.md`
   (raw payload provenance): historical

## Where new details go

- Write only what an agent needs and cannot see in the code: decisions with their
  reason, invariants, traps. Facts about the code stay in the code.
- A detail goes in the `CLAUDE.md` of the folder whose code enforces it. A longer
  explanation or an "as built" record goes in `docs/`.
- This root file changes only for something every session needs.
- State how things are, not what an issue changed. No per-issue "as built" notes.
  Replace a stale line instead of adding beside it.
- Limit: 30,000 characters per `CLAUDE.md`, warned by the pre-commit hook. Claude Code
  can cut a per-folder file off at 40,000 (the point depends on the model's window).
- Loading: Claude Code and opencode load a folder's file and its parents' when a file
  there is **read**, NOT for a bare search. So before changing an area, read its
  `CLAUDE.md`. A `foo.rs` beside a `foo/` folder does not trigger `foo/CLAUDE.md`.
  (Claude Code tested live; opencode from its source: only its read tool triggers it.)
- Do not add an `AGENTS.md`: opencode then ignores `CLAUDE.md` files. No `@path`
  imports (they load at start).
