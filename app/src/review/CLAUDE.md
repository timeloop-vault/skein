# app/src/review

The review pane (#212, epic #52): three scopes (branch, commit, pending) over
one unified-diff renderer. Comments, anchoring and sign-off are the daemon's.

## Module map
- `api.ts` (DTO mirror of skein-daemon `review_surface/dto.rs` + invoke
  wrappers; change both), `signoff.ts` mirrors `review_surface/signoff.rs`.
- `ReviewPane.tsx` (orchestration), `ReviewHeader.tsx` (base picker, scope,
  counts, accept-all, nudge, sign-off), `ReviewBody.tsx`, `FileList.tsx`,
  `CommitList.tsx`, `DiffBody.tsx` (hover to comment, shift-click to extend),
  `Thread.tsx`, `threadPlacement.ts`, `useReviewData.ts`.
- Accept / reject lives in `../liveContext/review.ts`.

## Rules
- A thread is never silently moved or dropped: one with no line renders above
  the diff with its original code (`threadPlacement.ts`).
- Call `refresh()` after every mutating action: accept and comments write no
  file, so no watcher tick would re-fetch. Refreshes are single-flight with one
  trailing rerun (`coalesce.ts`, #171).
- `useReviewDiscovery` (#221, called from `LiveContext.tsx`) runs for every
  active room, not only an open Review tab, and must stay off while the room is
  gated (missing folder, repo mismatch, #418): it would baseline a foreign repo.
- `skein://review-changed` matches on daemon AND room id (`changeEvent.ts`).
- `SignoffControl.tsx` (#214): none / approved / lapsed. Skein only records the
  approval; the AGENT lands the branch. Do not add git writes here.
- `SignoffStatus.required === false` hides every sign-off control, badge and
  notice and the land / lapsed nudges. Missing means required (older daemon):
  ask `signoffRequired`, never test the field.
- Nudge button (#238): pasted into the room's active harness, no picker. The
  prompt is picked from sign-off state then open-thread count (`nudges.ts`);
  bodies and user overrides come from `../nudgeRegistry.ts` (#355). Its enabled
  state is a hint; the daemon's gate decides.
