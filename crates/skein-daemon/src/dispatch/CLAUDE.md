# dispatch

The one place a `Request` becomes a call on the daemon's pieces (#794): one module
per command group, one exhaustive match. Every link ends here, so there is one code
path per command. Streaming commands get a typed `ClientStream` beside the request.

## Adding a group or command

- A file in `skein-proto`'s `request/`, a module here with `dispatch` and a `yields`
  fn (#920), and an arm in both `Dispatcher::dispatch` and `Dispatcher::yields`.
- A claim in `remote_scope/claims.rs` and a place in `peer_scope/`. Both matches have
  no wildcard, so it does not compile until someone decides.
- Sqlite or disk work goes to the blocking pool (#171).

## Origins (`context.rs`, `dispatch_with`)

`ConnectionOrigin` is Local, Remote (network listener only) or Peer. Order: peer
scope, then the remote gate, then the handler.

- **Peer** (#1108) may send the `peer` group and nothing else (`peer_scope`); nobody
  else may send it (`peer_only`). The `accept` group (#1208) is local only: Remote
  and Peer both get `local_only`. `mailDeliver` is handled (`../peer_mail/receive.rs`,
  #1111; `internal` without an agent API), as are the four listing commands
  (`../peer_rooms/serve.rs`, #1113); every other `peer` command is still
  `not_implemented`. A transport that acts before dispatch (opening a stream) calls `check` first.
- **Remote** (#982, `remote_scope/`): may reach the workspace root and stored rooms'
  folders, nothing else. Rules to keep:
  - paths are canonicalized by the OS, so `..`, symlinks and junctions cannot step
    out; a not-yet-existing path resolves through its deepest existing ancestor; a
    dangling link is refused;
  - on Windows a requested share or device path is screened as a string BEFORE
    any disk access (`../win_path.rs`; looking at a share contacts its server): a
    share only under a room or the root on it, a device path never;
  - then it is walked part by part, looked up by the literal (`\\?\`) spelling,
    and a link whose target fails that screen, or is a raw NT path (`\Device\`),
    is refused before anything follows it. A mounted volume (a `Volume{GUID}`
    root target) counts as a folder;
  - anything that follows links in a client's path goes through that screen
    first (`workspaces::scope::screen_on_disk`);
  - on Windows compare resolved paths with `workspaces::scope::is_under`, which
    ignores the `\\?\` prefix `dunce` keeps on long and device-like names, and
    ASCII case only;
  - a room folder that is a filesystem root is not part of the scope (it would open
    the whole disk);
  - ids that become file names are checked (`invalid_id`);
  - review paths go through the handlers' own `relative_key` / `abs_path`;
  - a worktree is made only under the workspace root, from a repo under it;
  - a folder-trust "yes" also needs its target folder (repo root or main checkout)
    in scope (#1120);
  - `trustedFolders` / `trustedFolderRemove` claim nothing; the handler filters the
    rows by the scope (`trusted_folders.rs`, #1134). A row outside it is only
    counted, and removing it answers the same `unknown_folder` as a missing key,
    so it cannot be probed for;
  - `structured.questions` without a harness id claims nothing; the handler keeps only
    rooms whose folder is in the scope (#1169). The per-harness form is not filtered;
  - `daemon.stop` is refused `local_only`;
  - the resolve-to-use gap (TOCTOU) is accepted.
- `defaultCwd` answers a Remote origin with the workspace root, else
  `no_workspace_root` (#1022); Local gets the home directory.
- `devices.openPairing` is refused `local_only` off the local socket and
  `not_listening` without `--listen`. `peers` `link`, `unlink`, `setEnabled` are
  `local_only` too.
- Design: `docs/skeind-p3-design.md`, "Files and path scope", "Slice 7 as built
  (#982)".

## Files for remote clients

- `fs.resolvePaths` (#991, `../fs/terminal_paths.rs`): a lexical check against room
  folders BEFORE any disk access (no stat of a UNC or device path), then (on
  Windows) the link screen, then canonicalize and check again. `null` outside every room, for a filesystem-root
  room, and past 64 candidates. It claims only `cwd`; the handler nulls the rest.
- `design.fetch` (#992, `design_fetch.rs`): one 1 MiB page of one preview file as
  `Reply::Bytes`, not a stream, served by the loopback route's own logic
  (`design::serve_path`). A refused path is a 404 reply. Each page re-renders; the
  client detects a change by digest.
- `workspaces` (#981, `../workspaces/`): optional root (`--workspace-root`), read
  only. `list` = main checkouts (`.git` is a directory, depth 3, cap 500), `browse` =
  sub-folders under the root. Refusals are bare codes. `browse` claims its path
  (the workspace-root rule), so the gate screens it, and it screens a link entry
  before following it.
