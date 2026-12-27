# skein-client

The connecting side of skeind (#795): `Client::connect` does the hello, then multiplexes
requests over one connection by channel id. Also per-call streams, ordered and blocking
`RequestNow`, the event subscription (#796) and calls the daemon makes of the client (#797).

## Rules

- MUST NOT depend on skein-daemon: the tray helper and the CLI reuse it. It depends on
  skein-proto and, on Windows, skein-pipe.
- When the link drops, every pending request fails with "daemon connection closed"
  (`CONNECTION_CLOSED`).
- Each `IncomingCall` is answered once with `reply`; a dropped one answers an error (#797).
- Windows: a pipe not owned by the current user is refused before any request is sent.

## Remote (`Endpoint::Remote`, #980)

- TLS pins one public key: SHA-256 of the SPKI. No name, date or chain check, but handshake
  signatures are still verified. Then the WebSocket upgrade with the bearer token and the hello
  over a byte-stream pump.
- `pair` is one pinned `POST /pair` with no retry: a failed attempt locks the address out on the
  host. The code and token never reach an error, Debug output or log.
- `close_reason` (`revoked`, `expired`, `replaced`) is readable once `closed()` resolves.
- `TlsSetup` is a failure before any network I/O; `Tls` is a handshake failure only (#1018).
- Design: `docs/skeind-p3-design.md`, "Slice 5 as built (#980)". The loopback wss tests live in
  skein-daemon (`transport/net/tests/client*.rs`), since this crate cannot depend on it.
