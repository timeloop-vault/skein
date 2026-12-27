# hosts

Remote skeind hosts (#987): the host list, device tokens and pairing. Only
`app.rs` touches Tauri (the real seams and `init`, called from `setup.rs` after
the daemon connection). `HostService` works through the `Pairer`, `Connections`
and `TokenStore` seams. The commands are in `../commands/hosts.rs`.

## Secrets

- The device token lives only in the OS keychain (service = bundle identifier,
  so build profiles stay apart; account = daemon id). Never in a file, log
  line, event, error message or `Debug` output. There is no file fallback.
- `probe` the keychain before a pairing code is spent.
- Windows writes with local-machine persistence (`keyring_core`): the `keyring`
  `Entry::new` default would roam the token with a domain profile.

## The list and the service

- `hosts.json` in the app data dir: seven fields per host, no token. A corrupt
  or unreadable file is an error, never an empty list, and is never
  overwritten.
- Every command that changes anything holds one async mutex for its whole run;
  no sync lock is held across an await; after a network call read the list
  again. Keychain and file calls run on the blocking pool.
- A failure after a successful pair leaves a device on the host: the error
  names it and `skeind devices revoke <id>`.
- `start_enabled` never fails startup; a keychain error is that host's state.
- `skein://hosts-changed` carries no payload.

See `docs/skeind-p3-design.md`, "Slice 12 as built (#987)", and
`docs/explainers/hosts-pairing.html`.
