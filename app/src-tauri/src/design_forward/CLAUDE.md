# design_forward

The design preview tunnel (#992): a loopback HTTP server that lets the design
iframe show a remote room's preview. `DesignForward` is managed in `setup.rs`
and binds `127.0.0.1` on first use (a bind failure is that command's error, not
a failed start; it rebinds if its task ended).

## Rules

- A remote room's `design_preview_base` returns `/preview/<token>/`. The local
  daemon keeps its own direct URL.
- One 256-bit token per (daemon, room), in memory only, never logged. The
  daemon and room come from the token only, never from the path or query.
- `Host` must equal the server's own address (DNS rebinding).
- Files are pulled with `design.fetch` pages of 1 MiB. A change between pages
  restarts once. Over 32 MiB (the daemon's own `MAX_SERVED`), a bad page, or a
  status outside 200-599 (or 204/304) is a 502.
- Removing a host forgets its tokens.
- This is app-to-daemon requests only: a remote daemon is still served no
  client calls (`design.*`, `files.dirty`, capture).

See `docs/skeind-p3-design.md`, "Slice 17 as built (#992)".
