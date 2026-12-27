# devices, tls_identity, peer_link

Who may connect to this daemon, and which daemons it connects to. Also covers
`../tls_identity/`, `../peer_link/`, `../owner_only_file.rs` and `../log_filter.rs`.

## Devices and pairing (#977)

- Only the SHA-256 of a device token is stored. One pairing is open at a time: a
  single-use code, 5 minutes, hash in memory.
- Deliberately no failed-attempt rule here: a wrong code neither voids nor consumes
  the pairing, or any network peer could burn it. Rate limiting is in
  `transport/net/`.
- `devices` itself has no network and no clock (`now_ms` is passed in) and logs no
  token, code or hash. The `devices` table is left out of the db snapshots.
- `connections.rs` tracks live connections so revoke and expiry can close them (#979).
  Revoking or expiring a device also revokes the peer credentials it minted.
- Design: `docs/skeind-p3-design.md`, "Slice 2 as built (#977)".

## TLS identity

- ECDSA P-256 key and self-signed cert in `<data_dir>/tls/`. Devices pin the SHA-256
  of the public key only, so the KEY must never change: an unreadable key is an
  error, never a reason to mint a new one. A key file that is not owner-only is
  refused. A copied data folder is the same daemon.

## Daemon links (`skeind` to `skeind`, #586)

- Accepting side (#1108): a peer credential (hash only, out of the snapshots) is
  narrow (see `dispatch/` peer scope). At most one active connection per credential,
  replaced only once a newer hello is accepted; pending ones are capped.
- Dialing side (#1109, `peer_link/`): one owner-only file per peer,
  `<data_dir>/peers/<daemonId>.json`, holding the secret token; one dial task per
  link. `Daemon::build` makes `PeerLinks`, `skeind` starts it once serving,
  shutdown stops it. A daemon refuses to link itself (`self_link`).
- Changes are announced as `skein://peers-changed`.
- The unlinked hooks (`PeerLinks` and `Devices`) tell the mail router of each link removed
  and each credential revoked, after the write and with no lock held. A mint that replaces
  a credential does not fire. A new way to end either must fire them.
- Design: `docs/skeind-p3b-design.md`, "Slice 2 as built (#1108)", "Slice 3 as built
  (#1109)".

## Secrets on disk and in logs

- Secret files are created owner-only (`owner_only_file.rs`: 0600 in 0700, or a
  protected DACL), never created wide and tightened after.
- `log_filter.rs` blocks what no log may hold whatever `RUST_LOG` says; both `skeind`
  and the app put it on their subscriber.
