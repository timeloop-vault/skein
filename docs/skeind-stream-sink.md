# Stream sink: per-call streams and binary reads (#578)

A daemon cannot import `tauri::ipc` (#575). `EventSink` (#577, see
[skeind-event-sink.md](skeind-event-sink.md)) covers broadcast events;
`StreamSink<T>` covers the stream one call opens: PTY output, harness
events, watcher ticks. Each command is now a thin Tauri wrapper that
wraps its `ipc::Channel` in a `TauriChannelSink` and calls a Tauri-free
`_impl`. The socket (#796) implements the same trait, with no change to
the impls, see "On the socket" below.

Figure: the stream path and the binary-read path. Renders
`stream_sink.rs` and `tauri_stream_sink.rs` in `app/src-tauri/src`;
non-normative, the code is authoritative.

```mermaid
flowchart LR
    W["Command wrapper (commands/*.rs)"] -->|"builds"| T["TauriChannelSink (tauri_stream_sink.rs)"]
    W --> I["_impl (Tauri-free, takes StreamSink)"]
    I --> E["Engine closure seam (PtyManager::spawn, ClaudeEventsManager::attach)"]
    E --> S["StreamSink (stream_sink.rs, Tauri-free)"]
    S --> T
    T --> C["Webview Channel.onmessage"]
    S -.-> N["Socket sink (transport/streams.rs, #796)"]
    N -.-> R["Socket client"]
    B["_impl returns Vec of u8"] --> W2["Wrapper wraps in ipc::Response"]
    W2 --> C2["Webview invoke result"]
```

## Streams per command

| Command | Item | Wrapper | Impl | A failed send |
| --- | --- | --- | --- | --- |
| `harness_ensure_running` (was `pty_spawn`, #731) | `PtyEvent` | `commands/harness_runner.rs` | `HarnessRunner::ensure_running` over `pty_spawn_with_sink` | ignored; the sink is replaceable and detach never kills |
| `claude_events_attach` | `ClaudeEvent` | `commands/harness_events.rs` | `claude_events_attach_impl` | one warn per attach, keeps sending |
| `opencode_events_attach` | `OpencodeEvent` | `commands/harness_events.rs` | `opencode_events_attach_impl` | ignored |
| `hermes_work_attach` | `HermesWorkEvent` | `commands/hermes_work.rs` | `hermes_work_attach_impl` | stops the `Poller` |
| `git_watch_start` | `()` | `commands/git.rs` | `git_watch_start_impl` | ignored |
| `git_head_watch_start` | `()` | `commands/git.rs` | `git_head_watch_start_impl` | ignored |
| `design_watch_start` | `()` | `design/commands.rs` | same file, no `_impl` | ignored |
| `structured_attach` (#938) | `StructuredStreamItem` | `commands/structured.rs` | `StructuredStream::attach` via `dispatch/structured.rs` | the sink is dropped and the subscriber removed |

## Binary reads

`read_image_bytes_impl` (`fs.rs`) and `image_bytes_impl`
(`review_surface/image.rs`, behind `review_image_bytes`) return
`Vec<u8>`; only the wrappers build `tauri::ipc::Response`. Decision for
this phase: bytes in, bytes out, in-process only. (That was the phase decision; since #800 the app
reaches the daemon over the socket, see below.) Deferred: whether the
wire carries binary frames or base64 in JSON (recon open question 9),
to be decided with the transport (#580 onward). Decided for streams in
#796: a PTY chunk is a raw `StreamBytes` frame. Binary reads still travel
in a response: `ResponseBytes` carries `Reply::Bytes` as it is, no
base64.

## On the socket (#796)

`transport/streams.rs` has `SocketSink<T>`, the `StreamSink<T>` of a
stream opened by a request on the socket. The connection chooses it from
`Request::stream_kind()` and passes it to the handler as a `ClientStream`
variant (`Unit`, `Pty`, `Claude`, `Opencode`, `Structured`). The command sees the same
trait as with Tauri.

- Encoding. A `PtyEvent::Data` is a `StreamBytes` frame with the chunk's
  bytes. The other `PtyEvent`s, `ClaudeEvent`, `OpencodeEvent`,
  `StructuredStreamItem` and `()` are
  `StreamJson` frames. The codecs are in `skein-proto` `wire/stream.rs`.
- `send` never blocks. It queues on the connection's outgoing queue and
  fails when the stream has ended, the connection is gone, an item is over
  the frame limit, or the connection's backlog passed its cap (which also
  closes the connection). A failed send is handled as the table above
  says, per command.
- Dropping the sink ends the stream with exactly one `StreamEnd`. The
  client's `StreamClose` ends it too, and later sends fail.
- On the client side the app's `SocketLink` decodes each item and calls the
  command's own sink from a forwarder task, so the Tauri channel sink and
  the engines are unchanged.
- The six requests that open a stream are every row above except
  `hermes_work_attach`, which `stream_kind()` does not list.

The wire is in [skeind-p2b-design.md](skeind-p2b-design.md), "Slice 7 as
built (#796)".

## Deliberate leftovers

- `pty_spawn_impl` takes a `stop_sidecar` closure: managed state is not
  `Arc`-wrapped and the exit callback must be `'static`.
  `OpencodeSidecarManager` is already a cheap shared clone, so a later
  phase can pass it directly. Since #731 the closure is built by
  `HarnessRunner` (from its own manager clone), not by a Tauri wrapper.
- Engines keep their `Fn(T)` closure seams; the `_impl` adapts the sink.
- `review.rs`, `design/commands.rs` and `review_surface/commands.rs`
  still mix wrappers and logic in one file (no `tauri::ipc` in their
  logic).
- `perf_cmds.rs` uses `tauri::ipc::Invoke` to time the invoke handler;
  client-shell only.
