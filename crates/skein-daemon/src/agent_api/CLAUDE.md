# agent_api

The agent-facing API (#213, epic #52 D8): an axum server on `127.0.0.1:0` inside skeind, serving
`/mcp` (MCP streamable HTTP, what the harnesses use) and a plain JSON `/api/*` mirror of the same
verbs. Full contract (verbs, arguments, refusal codes, caps, errors): `docs/agent-api.md`.

`verbs/` is the testable core, `mcp.rs` + `mcp/` the tool schemas and dispatch, `http.rs` + `http/`
the routes only, `phase_tap.rs` the hook routes' feed into the phase machine. `state.rs` is the shared server state, `auth.rs`
the bearer token, `client.rs` the seams for what the server asks a client. `agent_api.rs` (one
level up) lists the modules. The app keeps only 4 Tauri wrappers
(`app/src-tauri/src/agent_api/commands.rs`); their mail logic is `verbs/mail.rs`
(`unread_mail_impl`, `last_status_by_room_impl`).

## Refused by name (never add these)

A refusal by name gives the reason. A tool that is merely "missing" sends a model looking for
another way (a raw `rm -rf` on the worktree, say). Lists in `mcp.rs`.

- `resolve` and its aliases: an agent that can close its own comments removes the loop's only gate.
- `approve` / `sign_off` / `mark_approved` and aliases: **an agent cannot grant a sign-off**. It
  reads it through `review_status`. See `../review_surface/CLAUDE.md`.
- `archive_room` (points at `close_room`), `remove_worktree`, `delete_room`: archiving is
  reversible, destroying stays the user's decision. **Skein performs no git mutations** (D9 on #52).
- `trust_folder` and aliases (`TRUST_ALIASES`, #1120): only the user trusts a folder for a structured session.
- An agent can never answer a permission dialog, its own or another's.

## Identity and tokens

- **The bearer token is the scope.** One token per room; no request names a room.
  `X-Skein-Harness` is attribution (and mail routing), never authority.
- Deliberately cross-room reads: `find_rooms_for_path` (#354), `list_rooms`, `get_room`,
  `list_harnesses` (#356).
- The spawn mints or reuses the room token and sets `SKEIN_REVIEW_URL`, `SKEIN_REVIEW_TOKEN`,
  `SKEIN_ROOM_ID`, `SKEIN_HARNESS_ID`. MCP configs expand `${VAR}`, so the ephemeral port needs no
  agreement in advance.
- All tokens are revoked at every skeind start. A room's token is also revoked when the room is
  archived or removed (`token_lifecycle.rs`, a `RoomStore` observer, #734). A reopened room mints a
  new one at its next spawn; the old one reads 403, not 410.
- Non-localhost `Origin` is rejected (DNS rebinding).

## Rules

- `find_rooms_for_path` reads the disk itself, not `Room.gate`: a mismatched room is flagged
  `repo_mismatch` (`safe_to_remove` unchanged, #418); a retired room reports `retired: true` and
  `safe_to_remove` (#417).
- Linked daemons' rooms (#1113, `verbs/peer_listing.rs`): an agent's call never writes the room
  cache (on `listing_disabled` it wakes the refresher), no refusal or `reason` carries a peer's text, and an attribution is matched on daemon
  **and** room id (bare ids repeat across daemons).
- Comment writes must emit `skein://review-changed`: they touch only sqlite, so no watcher fires.
- `get_comment` / `get_diff` use `review_surface::query::file_impl`. Never re-anchor here: the agent
  and the reviewer must see the same answer.
- Tool groups (#534, `toolGroups` in `settings.json`, default on): a group that is off is hidden
  from `tools/list` and the instructions, and refused on call and on `/api`. Hook routes are never
  gated. A new verb belongs in a group.
- Mail (#327): a room id in `to` resolves **at send time** to the lead harness (first in room order
  that can read mail), so the row names a concrete recipient. Delivery into a waiting harness is not
  here: storing calls the `set_mail_hook` hook and `prompt_delivery/` gates and pastes (#733).
- `send_message` to `<daemonId>/<id>` (#1111, `verbs/mail_send.rs`) goes through `peer_mail/`'s
  router: a bare id is never looked up on a peer, no error or history `reason` carries
  peer-supplied text, no local mailbox gets mail (the caller's own harness gets
  `skein://mail-changed`, so the app refreshes the reported status) and only a `message_out` row is
  written. The rate cap counts local and outbox rows together.
- A delivery notice (a mailbox row with `notice` set) goes to the sending harness, else the room's
  lead. It is not a send: rate count, outbound history, latest status and the unread cap skip it.
- `create_room` (#330, #734) runs in the daemon with no webview round trip, in the background
  (never takes the user's screen). Kind/agent are resolved and a `prompt`'s deliverability checked
  **before anything exists**. The webview's per-folder memory and branch template are not used.
  With no client attached the daemon spawns the harness, else the client's view does. It is the
  most guarded verb (group switch, 5 per minute per calling room, 20 open agent-opened rooms per
  repo group).
- `close_room` (#411) only archives, only by the room named in the target's `createdBy`, never
  itself, and, while the target's project requires a sign-off (`spawn_settings::signoff_required`),
  only when that sign-off is approved for its **current HEAD**. No verb may ever write that setting:
  only the user changes it, or an agent could remove its own gate.
- `open_harness` / `close_harness` act only on the caller's room or rooms it created;
  `close_harness` never on the calling harness.
- Only design verbs (`design.*`, refused `no_client` with no client) and `files.dirty` (unsaved
  Files buffers before a close) ask a client (`ClientRequests` seam). Do not add more round trips.
- Design verbs (#512, #552) drive only the caller's room's design harnesses and take no focus.
  Exceptions, on purpose: `reveal: true` (switches the active harness only if the user is in that
  room) and `show_design_pane` (switches the active room).
- `context_status` (#689) reads only the calling harness and sends nothing.
- Room/harness `url`s (`links.rs`, #812) use the build's own scheme and are omitted when skeind got
  none (`--link-scheme`, #1093).
- Plan-usage route (#900): any room-token holder can post and the latest report wins account-wide
  (accepted: display only). Never log the body.
- `PermissionRequest` pings for a structured harness are ignored (`phase_tap.rs`): the ACP request
  is the signal. In post-exit-shell mode only a matching shell claim accepts one. Claude
  `SessionStart`/`SessionEnd` do not feed the phase here; the webview decides them.
