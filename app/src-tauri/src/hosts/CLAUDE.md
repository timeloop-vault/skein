# hosts

Remote skeind hosts (#987): the host list, device tokens and pairing. Only
`app.rs` touches Tauri (the real seams and `init`, called from `setup.rs` after
the daemon connection). `HostService` works through the `Pairer`, `Connections`
(with `Peers` as its supertrait) and `TokenStore` seams. The commands are in `../commands/hosts.rs`.

## Secrets

- The device token lives only in the OS keychain (service = bundle identifier,
  so build profiles stay apart; account = daemon id). Never in a file, log
  line, event, error message or `Debug` output. There is no file fallback.
- `probe` the keychain before a pairing code is spent.
- Windows writes with local-machine persistence (`keyring_core`): the `keyring`
  `Entry::new` default would roam the token with a domain profile.

## The list and the service

- `hosts.json` in the app data dir: no token, ever; the two peer credential
  ids are optional. A corrupt or unreadable file is an error, never an empty
  list, and is never overwritten.
- Every command that changes anything holds one async mutex for its whole run;
  no sync lock is held across an await; after a network call read the list
  again. Keychain and file calls run on the blocking pool.
- A failure after a successful pair leaves a device on the host: the error
  names it and `skeind devices revoke <id>`.
- `start_enabled` never fails startup; a keychain error is that host's state.
- `skein://hosts-changed` carries no payload.

## Daemon links (`link.rs`, #1110)

- The peer token goes from the mint answer straight into `peers.link`: never in
  `hosts.json`, a log line, an error or the webview.
- The credential id is saved before the local daemon gets the token, so a
  credential in use is never unknown to the app.
- `pendingRevoke` holds a credential still to be revoked on the host; it is sent
  when the host is connected and the local daemon's id is known.
- A re-pair that unlinked makes the id pending before anything else can fail.
- Remove needs the local daemon to confirm the unlink (or `unknown_daemon`),
  with or without a saved id: it may hold a link this list does not know of.
- The state emitter calls `app::on_state` under the supervisor's state lock, so
  it only spawns.

See `docs/skeind-p3-design.md`, "Slice 12 as built (#987)", and
`docs/explainers/hosts-pairing.html`.
