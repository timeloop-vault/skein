# app/src/pendingRooms

New room while `git worktree add` runs (#449). Client-only: the daemon never
hears of a pending room, it is not in the rooms projection, and it is gone if
the app closes. The dialog only validates (`planRoom`) and closes.

- `pendingRooms.ts` (job store), `pendingView.ts` (which placeholder shows and
  which room is on screen), `usePendingRooms.ts` (lives in App: a job outlives
  the dialog), `AppLayout.tsx`, `PendingRoomTab.tsx`, `PendingRoomCard.tsx`,
  `pendingCardText.ts`, `pendingShortcuts.ts`.
- The finished room takes focus only if its placeholder is still on screen (an
  open Control Center covers it); otherwise a notice is sent.
- While a card covers the workspace no harness counts as viewed (badges and
  toasts still fire), and actions on the hidden room are ignored. The workspace
  stays mounted, so PTYs and terminals survive. `AppLayout` is one tree so an
  open New room dialog keeps its input.
- A failure stays as a placeholder with git's reason; Retry resumes at the
  failed step, on the same daemon.
- Room and harness ids are fixed per job, so a retry after a lost reply cannot
  make a second room (refusal `exists` = created, only on a retry of the room
  step). A retried worktree step adopts an existing worktree only when no room
  or other job uses that folder.
- The client removes nothing from disk; skein-git's `add_worktree` rolls back
  what it made when the add fails.
