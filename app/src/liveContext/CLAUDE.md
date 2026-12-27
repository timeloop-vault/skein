# app/src/liveContext

The right pane's card stack (#80): Activity feed and Plan card, plus
`RoomSubtitle.tsx`. Authority for UI intent, most to least binding:

1. the shipped code here (`payload.ts`, `rows.tsx`, `toolRows.tsx`, `store.ts`)
2. `docs/live-context-d2-buildmap.md` (payload shapes, kind dispatch)
3. `docs/live-context-handover.md` (design intent, row treatments)
4. `docs/live-context-design-brief.md`, `docs/live-context-recon.md` (history)

## The #1 trap
The handover's row labels (`edit`, `read`, `bash`, `todowrite`, ...) are NOT
backend `kind` values. Dispatch is `row.kind` (`tool_call` / `patch` /
`plan_change` / ...) then `payload.tool`, with `payload.is_error === true`
short-circuiting to the error row. A `switch(row.kind)` on handover labels
matches nothing.

## Module map and rules
- `store.ts`: backfill of the newest 500 rows (`BACKFILL_LIMIT`) plus the live
  `harness-action` tail, room-scoped, kept sorted by row `id`; the feed
  re-orders by timestamp (`activityOrder.ts`). Both cards render from this one
  array. `roomActionsRun.ts` keeps per-run seen sets (#740,
  StrictMode).
- `roomFold.ts`: derived state (plan, totals, subtitle, idle basis) is folded
  once per row, not rescanned (#593). `roomRows.ts` trims the feed only when it
  re-pins the tail (on reveal; a higher hard cap while visible), so the viewport
  is not yanked.
- All payload-shape divergence belongs in `payload.ts` / `toolRows.tsx`. Treat
  payloads as opaque: a missing field reads undefined, never throws.
- `plan.ts`: the Plan card merges all harnesses in the room (accepted).
- `feedItems.tsx` is a barrel over `feed*.ts(x)` (#460).
- `review.ts` (#211): accept / reject / `attributeHunks`, used by the review
  pane. Hunks are echoed back exactly as received; there is deliberately no
  reject-all. Accept never writes disk.
- `diff.ts`: only the render shape and the two harness patch parsers, not a
  diff source.
- `useGitBranchWatcher.ts` watches only HEAD (`git_head_watch_start`, #595), so
  a build in the worktree ticks nothing.
- Idle is receipt-based too (`useIdleBasis.ts`): opencode live
  rows can carry `ts=0`.
