# review

The review baseline (#211, epic #52 D3/D4): per (room, file), the content the user last reviewed
(`review_baselines` table). `../review.rs` holds capture, pending, accept and reject;
`discovery.rs` the watcher-driven capture. The pure diff/accept/reject model is `skein-review`.
The review the user reads is `../review_surface/`.

## Capture

- A baseline comes from the git **HEAD blob**, and is **never moved by capture** (insert if
  absent). Not tracked at HEAD (untracked, ignored, non-git, unborn HEAD) = `Missing`, so the file
  reads as fully added. Over-reporting is the safe direction; one accept settles it. A pending
  change must never be silently absorbed.
- Captured the moment a **live** `patch` row is recorded (`note_patch`, called by the harness
  adapters). **Never on backfill**, and never later from the frontend: HEAD has already moved past
  the edit then (the agent may have committed), and nothing would show as pending.
- Watcher discovery (#221) catches what emits no `patch` row (shell writes, hand edits, the `files`
  harness). Such a row has an empty `harness_id` (no chip) until a later `patch` row claims it. A
  race between the two must keep the content and still move the attribution (`insert_or_attribute`).
- One `git status` catch-up runs when the watcher starts, for changes made while Skein was closed.
  A non-git room has no status, so it only discovers from live ticks.
- Discovery skips build-output dirs (`DEFAULT_IGNORED_DIRS`: `target`, `node_modules`, ...) even if
  tracked, and takes at most 500 new baselines per live batch (#658; a build wrote up to 230 MB in
  10 minutes). The catch-up is uncapped. Git-ignored paths are dropped too (#636).

## Accept and reject

- **Accept moves the baseline and writes nothing. Reject writes the file and moves nothing.**
- The pending view is `baseline -> worktree`: a file clears when reviewed, not when the agent
  commits.
- Rejecting every hunk of a file the agent created deletes it. A baseline not stored as text cannot
  be restored.
- Whole-file actions echo the rendered content hash back and are refused if the file changed.

## Gated rooms

- Discovery must not run while a room is gated (`Room.gate`, #418), or a foreign repo's files get
  baselined. The webview enforces it (`useReviewDiscovery`, `app/src/review/CLAUDE.md`).
