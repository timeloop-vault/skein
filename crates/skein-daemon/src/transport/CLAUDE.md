# transport (and client_router)

How clients reach the daemon: the local socket (owner-only named pipe on Windows,
Unix socket elsewhere), the network listener (`net/`, TLS + WebSocket) and the
in-process link. All end in the `DaemonLink` trait (`mod.rs`) and `dispatch/`.

`connection.rs` = hello and frame loop (`hello.rs`), `outgoing.rs` = the writer
queue, `streams.rs` = per-call streams, `events.rs` = the event subscription,
`client_calls.rs` = daemon-to-client calls, `listener*.rs` = sockets.

## Link rules

- `request_now` (#920) is non-yielding: a request whose group's `yields` table says
  it can await is refused BEFORE dispatch, so a refusal has no effect.
- `request_ordered` (#907) queues a `RequestNow` frame in call order without
  blocking (PTY write, resize, redraw); no Tauri command blocks the main thread on
  the daemon.
- `request_with` fails closed (`remote_unsupported`): a link that does not know about
  origins must never run a remote request as local.

## Connection rules

- Requests are handed over in arrival order; at most 256 in flight (a permit is held
  until the response is written).
- One unbounded FIFO queue per connection, on purpose: response before first event,
  `StreamEnd` last on its channel, and item order are FIFO guarantees two queues
  cannot keep. Stream and event producers never block; past 64 MiB
  (`MAX_STREAM_BACKLOG`) the connection is closed.
- Exactly one `StreamEnd` per stream. A subscription buffers until its response is
  queued.
- A new `subscribe_live` floor and replay are taken under one lock, so an event
  arrives once. Some events get a seq but are not replayed (re-read from sqlite).
- A peer daemon connection (#1108) may send only `peer` requests and call replies;
  refused before any stream opens. Its `Subscribe` is refused.
- `SocketServer`: `claim` (takes the endpoint) before the daemon is built, `attach`,
  then `serve`; early clients wait for their hello.
- Wire form, frame kinds: `docs/skeind-p2b-design.md`, "Slice 6 as built (#795)",
  "Slice 7 as built (#796)".

## Daemon-to-client calls (`../client_router/`, #797)

- Route by capability, never to "the webview": `design.*` asks every capable client,
  first success wins; `files.dirty` needs an answer from every capable client;
  screenshot goes to one client at a time, the in-process one first. A follow-up
  capture goes to the client that answered (its pixels mean nothing elsewhere).
- The in-process client has every capability except `Peer`, only while attached;
  socket peers have what their hello announced. No capable client = refusal.
- A network device can claim `app` in its hello. What must mean "the user's own app is
  here" (`accept.status` `appConnected`) asks `has_local_view_client` (#1210).

## Network listener (`net/`, #978, #979)

- Order: TLS, HTTP, `GET /ws` upgraded only with a valid device bearer token (401
  uniform), then the ordinary frame protocol as a byte stream over the WebSocket,
  origin `Remote`. `POST /pair` shares the port. Never log a token or
  `Authorization`.
- The failure limiter runs before any db lookup (a flood must not occupy sqlite):
  per address (IPv6 by /64), doubling lockout; a check during a lockout does not
  extend it.
- Bounds (`NetLimits`, `mod.rs`): per-source share of unauthenticated slots (8),
  8 live connections per device (429), ping 20 s, silence 60 s, expiry sweep 5 s.
- Revoke or expiry closes the device's live connections (1008).
- Loopback tests of `skein-client` against this listener live in `net/tests/`
  (`skein-client` must not depend on the daemon).
- Design: `docs/skeind-p3-design.md`, "Slice 3 as built (#978)", "Slice 4 as built
  (#979)", "Slice 5 as built (#980)".
