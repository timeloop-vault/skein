# app/src/hostFolder

Folder picker for a room on another host (#990, D14).

- `HostFolderPicker.tsx`: the host's checkouts (`workspaces_list`) first, then
  Browse (`workspaces_browse`), never above the workspace root.
- Paths are the HOST's: compare and cut them as strings only
  (`parentWithinRoot`), never normalize or look them up on the local disk.
- `useRoomFolderPick.tsx` picks native dialog (local room) or this picker
  (remote room), for `MissingFolderCard` and `RepoMismatchCard`.
