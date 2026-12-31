# review_surface

The review the user reads (#212, epic #52 D1/D5/D6/D7): scopes, per-file diff, comment threads and
the sign-off. The Tauri commands are in `app/src-tauri`; the dispatcher arms in `dispatch/`.
Module map: the doc comment of `../review_surface.rs`.

## Scopes

- **branch** (default): `merge-base(HEAD, base) -> working tree`. The only view that counts
  committed and uncommitted work together.
- **commit**: one commit against its first parent.
- **pending**: `baseline -> disk` (`../review/CLAUDE.md`), the only scope with accept/reject.
- Base ref is guessed per repo, overridden per room in `review_settings`.

## Threads and anchors

- A comment **anchors on the text it was written against, never on a line number**. Every thread
  re-anchors on file open and the new position is written back; the anchor text never is.
- **Never silently moved, never silently dropped.** A guessed placement reads `outdated`; a thread
  that cannot be placed renders above the diff against its original code. The matcher is pure, in
  `crates/skein-review/src/anchor.rs`.
- `write.rs` takes the anchor lines the caller rendered. Do not re-read disk there: an agent edit
  between click and submit would make the anchor wrong from birth.
- Comments carry an `author` from the first migration (D7), so agent replies are only rows.
- `review_viewed` stores the **content hash** the user looked at, which gives "changed since I last
  looked".
- Element threads (#434) and proposals (#436) come from the preview iframe and are untrusted:
  `element.rs` / `proposal.rs` are the authority on caps. Skein never writes source for a proposal.
- `dto.rs` has a hand-written mirror in `app/src/review/api.ts`: change both (#69).

## Sign-off (#214, epic #52 D9 as corrected)

- One `review_signoff` row per room: the reviewer's approval, **the only thing in Skein an agent
  treats as permission**.
- **Keyed to `head_sha`.** An approval names the commit it was granted against; a later commit
  makes it `stale`, never silently covering unread code. Granting reads HEAD fresh, never a sha
  from the caller. No readable HEAD = stale, not approved.
- **An agent cannot grant one.** It reads it through `review_status`; write names are refused in
  `agent_api`.
- Unresolved threads never block; the counts travel with the status so the reviewer decides.
- Whether a sign-off is required is a user setting (default, plus per project), resolved only
  by `../spawn_settings/projects.rs`. No agent path writes it. A project is its root commits,
  so all copies of a repo on a daemon, forks included, share one setting. The folder is the key
  whenever the room has no recorded repo identity (no git, shallow clone, no commits, or not
  looked at yet). An On stored for the folder still applies once it has one; an Off does not.
- **Skein performs no git mutations.** It does not commit, merge, push or open pull requests:
  strategy, forge and PR shape are in the repo's own `.claude/skills/` and `CLAUDE.md`, and the
  agent reads them. Skein owns only whether the human said yes. #229 tried landing and was reverted.
  A tested git-CLI write layer is at `2bcae5a` (tag `archive/214-land-actions`): lift it, do not
  rewrite it, if an issue ever needs writes.
