# daemon_conn

The app's connections to skeind (#800, #985): one `Supervisor` per daemon, held
in a `DaemonSet`. Everything outside the socket is injected through `Seams`
(launcher, process killer, state emitter, events, calls), so tests need no
Tauri app and start no process. `launcher.rs` has the production seams
(`ProcessLauncher`; `remote_seams` has no launcher and no tray).

## Which daemon

- `resolve(daemon)`: none is local; an id is local when the local daemon's hello
  said that id, else a remote entry, else `unknown daemon <id>`.
- `DaemonKind::Local`: the build string must match exactly, and the app may
  start skeind and the tray, stop and restart it.
- `DaemonKind::Remote { daemon_id }`: protocol match only; never launched, no
  tray, stop and restart refused (`require_local`).
- `add_remote` shuts down a supervisor of the same id first; `remove_remote`
  ends one for good (no event after `stopped`). The host service calls both
  (#987, `../hosts/`).
- A remote address that answers with the local daemon's id is refused.
- A remote gets a hello with no capabilities and every call it still makes is
  refused. The app answers client calls for the local daemon only.
- Every forwarded event gets a top-level `daemon` (the id), `tagging.rs`.

## Connect and reconnect

- `connect_or_start`: connect, else (local) start skeind and poll up to 30 s.
  `adopt` checks the build, subscribes events, installs the `SocketLink` and
  starts the tray (skipped when the build has no scheme).
- A lost local connection re-runs connect-or-start, so a killed skeind is
  replaced. Backoff: local 1/2/5 s, remote 1/2/5/10/30 s, the last repeating;
  a rate limit's `Retry-After` is the floor.
- `skein://daemon-stopping` (#1028): the local daemon goes `Stopped` and is not
  reconnected until an explicit start. A remote one may be restarting or
  updating, so it is retried like a lost link.
- State goes to the webview on `skein://daemon-state` with `daemonId`/`isLocal`.

## Remote failures (`remote.rs`, #987)

- `classify_remote` is exhaustive over `ConnectError` on purpose: place every
  new variant.
- `DaemonState::Refused { reason }` is terminal until the user acts and is never retried by
  the app: revoked, expired, unauthorized (a repeated 401 is a lockout),
  keyMismatch, deviceLimit, wrongDaemon, noToken, badEndpoint (#989),
  tlsSetup (#1018). `Mismatch` is not retried either.
- Only `failed` retries by itself. `Tls` is `failed`: since #1018 it means the
  handshake only.
- No message here may contain the device token or a pairing code.

## Restart and stop

- A version mismatch installs no link. A build mismatch is asked to stop over
  an extra connection. A protocol mismatch cannot be asked, so it is ended by
  the pid in `<data_dir>/skeind.pid`, only after checking the executable is
  this profile's skeind (`process.rs`). Cost: it skips its exit flush (about
  2 s of room edits can be lost; on Unix harness process groups may linger).
- `restart` never acts on a remote daemon.
