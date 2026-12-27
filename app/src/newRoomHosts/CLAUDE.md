# app/src/newRoomHosts

The New room dialog's host half (#990), mostly pure. The folder browser for a
remote host is in `../hostFolder/`.

- `hostOptions.ts`: local first, then each enabled paired host; not connected,
  no workspace root, checking and error are disabled with a reason. The picker
  shows only when there is a host beyond this computer.
- `hostChoice.ts` (`startingFolder`, `worktreeRootProblem`, `targetProblem`):
  a path from one host is never carried to another.
- `hostPaths.ts` (`isUnderRoot`): lexical string check, never disk or Node
  `path`; the host's path style may differ. A remote host's proposed worktree
  path must lie under its workspace root.
- `scopedMemory.ts`: remembered choices per (daemon, path) in
  `NewRoomMemory.hosts`; local stays at the top level (not migrated).
- The target daemon gets every probe, the worktree write and the create. See
  `docs/skeind-p3-design.md`, "Slice 15 as built (#990)".
