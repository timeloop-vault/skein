# Remote mode: acceptance record

This is the live check of the acceptance lines of #585, done for #995 on
2026-12-20 against main at `1cd33bb` (PROTO_VERSION 16). It records what
was measured, what passed, and what was not checked. The user guide is
[remote-mode.md](remote-mode.md); the design is
[skeind-p3-design.md](skeind-p3-design.md). Host names, addresses, ids and
paths are left out on purpose: the repo is public.

## Setup

- **Client:** a Windows 11 desktop, a dev build of main at `1cd33bb`, in an
  isolated profile (own identifier, data dir and ports). It was driven
  over the WebView's debugging port and the app's own commands.
- **Host A:** macOS (arm64). skeind built from `1cd33bb`, packaged with
  `scripts/package-host.sh`, installed and started as
  [skeind-host.md](skeind-host.md) says (a launchd LaunchAgent), listening
  on its Tailscale address. Link: Tailscale, direct path, about 4 ms
  (min 4, median 4, max 68 ms over 10 pings).
- **Host B:** Debian 12 x86_64 under WSL2 on the client machine, same build
  and package, installed per the guide (systemd user unit, linger on, no
  sudo). Link: the local WSL NAT link, not an overlay.
- **Third daemon**, temporary, for the version check: skeind built from
  `e2a1dab` (PROTO_VERSION 15), started by hand on host B's machine on
  another port, with its own identifier and data dir.
- Each host had a workspace root with two checkouts. One room was made on
  each host against a checkout, with the same room id on both daemons.
- Not available: a relayed (DERP) Tailscale path and a second simultaneous
  client.

## Results

| # | Line | Verdict | Evidence | Not checked |
|---|---|---|---|---|
| 1 | Create a room on another host and work in it: terminal, feed, review, files, design preview | pass | hosts A and B, all six areas; a human checked the host picker and the on-screen preview | none |
| 2 | Two daemons with rooms of the same id are shown, opened and routed correctly | pass | two tabs, own badges, own harnesses, rename hit one daemon | none |
| 3 | A remote harness's Claude JSONL and opencode SSE are tailed on the host and the client gets events | pass with a part not checked | Claude on B, opencode on A | a full opencode model reply |
| 4 | Harnesses find `claude` and `opencode` via the host's login-shell env, started non-interactively | pass | systemd on B, launchd on A, missing tool named | none |
| 5 | Resize reaches the remote TUI in one hop, last-active-client sizing | pass with a part not checked | 26-34 ms on A, 88-91 ms on B | last-active-client sizing with two clients |
| 6 | The review pane reads worktree, watcher and git on the host | pass | see line 1, plus a `review-changed` event | none |
| 7 | A remote harness calls review tools and mail and gets nudges via the agent API on its host's `127.0.0.1` | pass with a part not checked | host B, real Claude Code turns | host A (no model login) |
| 8 | A revoked token is refused on the next request and its open connection is closed | pass | host B, close in about 2 ms | none |
| 9 | An incompatible `proto_version` gets the documented outcome | pass with a part not checked | PROTO 15 daemon against a 16 app | host newer than the app |
| 10 | Tests cover token issue, revoke, expiry and the fs scope against `..` and symlink escapes | covered by tests; live side pass with a part not checked | scope refusals seen live | token expiry live |
| 11 | `cargo test --workspace`, the app's `cargo test` and `npm test` pass | pass | all three ran green on Windows, 2026-12-20 | Linux and macOS runs |

### Line 1: work in a remote room

Passed on host A and host B.

- **Create:** `createRoom` through the app's room command path with the
  host as target; accepted, revision 1.
- **Terminal:** a shell harness printed the host's own hostname, OS and
  architecture and the room folder path on the host.
- **Feed:** with an agent harness (line 3), the Live Context feed showed
  `user_prompt`, `tool_call` and turn rows.
- **Review:** the branch and pending scopes listed the host worktree's
  files. A line appended on the host outside Skein showed as a pending
  hunk. A comment thread was created and read back.
- **Files:** list, read and write worked. Writing to a path that does not
  exist yet is refused ("No such file or directory"). Creating new files
  is a documented later stage, the same as for local rooms.
- **Design preview:** the preview URL is the app's loopback forwarder.
  `index.html` fetched 200 through the tunnel. An edit on the host showed
  on re-fetch and the iframe reloaded itself.
- **Visual check by a human** of the New room host picker with the folder
  browser on a remote host (#990) and of the on-screen preview of a remote
  room (#992), 2026-12-20: both looked right.

### Line 2: same room id on two daemons

Both rooms were listed under their own daemon, in two tabs with their host
badges. Each tab opened its own harnesses and folder. A rename sent to one
daemon changed only that daemon's room.

### Line 3: transcript and event tailing

- **Claude on host B:** phase updates arrived with the transcript adapter's
  sources (user-prompt, end-turn, permission-request, session-start), and
  action rows (`user_prompt`, `tool_call`, `turn_cost`, `turn_duration`).
  The transcript file was on the host.
- **opencode on host A:** the daemon connected to the TUI's event stream on
  the host, the client received the idle event with the opencode adapter's
  source, and the session id was captured on the harness record. A full
  model reply from opencode was not checked: that host had no provider
  licence.

### Line 4: login-shell environment

- **Host B (systemd):** the unit's own environment is bare. The daemon's
  login-shell probe captured a PATH with the user's local bin dir, and
  `claude` spawned.
- **Host A (launchd):** `opencode` and `claude` both spawned from the
  probed PATH.
- **Missing tool:** adding opencode on host B, where it is not installed,
  showed in the pane "[skein] failed to start: spawn_failed: Unable to
  spawn opencode because: No viable candidates found in PATH ...", naming
  the PATH searched.

### Line 5: resize

One hop passed. A resize of the app window reached the host shell's own
SIGWINCH after 26-34 ms on host A (Tailscale) and 88-91 ms on host B.
The host's `stty size`, the client grid and the daemon's stored `lastSize`
agreed after each resize. The process chain on both hosts was skeind to
shell, with no tmux or ssh layer. A full-screen Claude TUI redrew at the
new size. Last-active-client sizing needs two clients and only one was
used; the daemon's frame-hub tests cover it.

### Line 6: review on the host

See line 1. A `review-changed` event also crossed the link when the host's
agent replied.

### Line 7: agent API on the host

Passed on host B with real Claude Code turns. The agent called
`review_status`, `list_comments`, `read_messages` and `reply` through the
injected MCP config. The reply showed in the client with an agent author.
Mail sent from the room's shell harness to the agent API on the host's
`127.0.0.1` returned 200, and the nudge was pasted into the waiting agent,
which then read the message. The harness's API URL host and port matched
the daemon's "agent api listening on 127.0.0.1" log line. The MCP tool
calls raised Claude Code's own permission dialog, and the client showed
phase `permission`. Not checked on host A: no model login there.

### Line 8: revoke

Passed on host B.

1. `skeind devices revoke` on the host: the host closed the open
   connection about 2 ms later (log reason `revoked`).
2. The client showed "revoked" about 50 ms later, without sending
   anything.
3. A request then failed with "the Skein daemon is not connected".
4. A manual retry was refused by the host (log cause `revoked`).
5. The app did not retry by itself: no attempts in 108 s.
6. The room's tab was dimmed, with an "Access revoked ... Pair again in
   Settings, Hosts" card.
7. Pairing again replaced the entry in place and the room came back live.

After a manual retry the shown reason reads "unauthorized" instead of
"revoked". The host answers every refused token with the same 401 by
design.

### Line 9: version mismatch

Passed against the PROTO 15 daemon. Pairing succeeded (plain HTTPS). The
daemon refused the hello ("refusing a client with another protocol
version client_version=16"), and the host's state was mismatch (protocol,
daemon 15, app 16). Settings, Hosts showed "Version mismatch ... The host
speaks an older protocol version (15) than this app (16). Run `skeind
update` on the host." with Retry and Remove. The status bar showed
"<host>: needs update". The app made no further attempt in 98 s. The
direction "host newer than the app" was not checked live.

### Line 10: tests and scope

The token, revoke, expiry and scope cases are covered by the test suites.
Live, reads of a path outside every room and the workspace root, and `..`
escapes, were refused `outside_remote_scope`. A path inside the workspace
root but outside the room was refused "path is outside every room's
folder". Token expiry was not exercised live.

### Line 11: test suites

`cargo test --workspace`, `cargo test --manifest-path
app/src-tauri/Cargo.toml` and `cd app && npm test` all passed with no
failures on the Windows client machine on 2026-12-20, on the tree this
record is committed with (docs only on top of `1cd33bb`). They were not
run on Linux or macOS for this pass.

## Keepalive and reconnect

Measured on the Tailscale link to host A (direct path). The values in the
code: both sides ping every 20 s; 60 s without an inbound frame is a dead
peer; the app retries a lost remote host after 1, 2, 5, 10 s and then every
30 s; a connect attempt times out after 10 s; there is no jitter.

| What | Code value | Measured | Verdict |
|---|---|---|---|
| Idle hold | ping every 20 s | 7 min idle: still connected, same generation, no close on either side | holds |
| Silent link loss, host side | drop at 60 s without a frame | host dropped the client 60 s after the last frame it received | holds |
| Silent link loss, client side | up to 60 s | left `connected` after 31 s | sooner than the rule |
| Retry gaps | 1, 2, 5, 10 s, then 30 s | 1.05, 1.86, 5.03, 10.05, 29.9, 29.9, 29.9 s | holds |
| Connect timeout | 10 s | each failed attempt took 10.0 s | holds |
| Recovery | next scheduled attempt | connected 7 s after the link came back | holds |

Notes:

- **Idle hold:** there was steady small periodic traffic on the daemon's
  socket. The frame cadence was not resolved finer than 10 s samples.
- **Silent link loss:** the host was taken off the tailnet. The client left
  `connected` sooner than the 60 s rule, most likely because its next ping
  failed to send once the route was gone. A path that silently swallows
  packets would take the full 60 s; that case was not measured.
- **Retry gaps:** measured from failure to next attempt. No jitter was
  visible, which matches the code.
- **Recovery:** the connect itself took 0.3 s. The listener bound to the
  Tailscale address answered again by itself, with no service restart. The
  shell PTY on the host was the same process before and after.
- **While offline:** the room's card read "Host offline ... cannot be
  reached. Skein retries by itself." and the status bar read
  "<host>: offline".
- **Not measured:** a relayed (DERP) path, a lossy path, a path that drops
  packets silently.

Conclusion: the host's 60 s drop, the retry gaps and the connect timeout
were measured as coded. An idle connection stayed up for 7 minutes, which is
consistent with the 20 s ping, but the ping cadence was not isolated, and
the client's own 60 s silence rule was not isolated either (it noticed the
loss after 31 s, most likely through a failed send). No value was changed.
The design text's "with jitter" was never implemented; on 2026-12-20 it was
decided to keep it that way and correct the text, because a host has one or
two desktop clients.

## Host guide check

[skeind-host.md](skeind-host.md) was followed literally on both hosts.
Every step of sections 3 to 9 worked as written, on macOS (launchd) and on
Linux (systemd). Section 2 (download and minisign) was skipped, because the
package was an unsigned local build. An unauthenticated `GET /ws` from the
client answered 401 on both hosts.

Two things came out of it:

- Section 3 said a local build prints `0.0.0-dev` for `skeind --version`.
  A source build prints the Cargo version with a `-dev+<short sha>` suffix.
  The guide is corrected.
- Cosmetic, not fixed: the macOS `sed` step also rewrites the placeholder
  names inside the plist's own header comment.

## Findings

Behaviour that is as built but worth knowing.

- **F1. Blank window.** With a profile that has remote rooms but no local
  room, a reload renders nothing: no active room is chosen when rooms
  arrive from a host after boot (#1026). Fixed in #1026.
- **F2. Enter for shell on a remote harness.** "Press Enter for shell" on
  an exited or failed remote harness asks the host to run the client's
  shell. A Windows client made a Linux host try `powershell.exe`
  (#1027). Fixed since: the app now asks the room's own daemon for its
  shell.
- **F3. Host restart is not retried.** A host daemon restart or stop
  (service restart, `skeind update`) is announced to clients. The app then
  shows the host as stopped and does not reconnect by itself; Retry now
  connects again. This is the documented "a stopped connection is never
  retried" limit (#1028). Fixed since in #1028: the app now retries a remote
  host after an announced stop, like a lost link.
- **F4. Log lines carry no daemon id.** The app's log lines about a lost
  or refused daemon connection name no daemon, so with several hosts they
  cannot be told apart from the log alone (#1029). Fixed since in #1029: the
  lines carry the daemon id and whether it is local.
- **F5. Claude Code's own prompts.** Claude Code asks for folder trust on
  its first start in a host folder, and its own MCP permission dialog
  appears on first use of the Skein tools. Both are Claude Code's and are
  answered in the pane.
- **F6. First prompt to a fresh opencode.** `harness_send_prompt` to a
  freshly started opencode harness is refused until its adapter has seen a
  session. Typing the first prompt works. Not specific to remote mode.
- **F7. Logins are per host.** Claude Code and opencode must be logged in
  on the host as the daemon's user ([skeind-host.md](skeind-host.md),
  section 5).
- **F8. Empty harness id blanks the window.** A feed row with an empty
  harness id blanks the whole window: the Live Context card throws while
  rendering it and, with no error boundary in the app, the whole UI
  unmounts. It happened in the pass after a mail was sent through the agent
  API with the room token and no harness header. Not specific to remote
  rooms (#1030).

## Not checked

- A relayed (DERP) path, a lossy path and a path that silently drops
  packets: none was available. The 60 s dead-peer rule was seen only on a
  clean route loss.
- A second simultaneous client, so last-active-client sizing was not seen
  live (frame-hub tests cover it).
- A host newer than the app: only an older host (PROTO 15 against 16) was
  built for the check.
- Token expiry: not exercised live (unit and net tests cover it).
- A full opencode model reply: host A had no provider licence.
- Agent tools (review, mail, nudge) on host A: no model login there.
- The test suites on Linux and macOS: they ran on Windows only for this
  pass, see line 11.
