//! The task behind one socket stream: items arrive as raw `StreamItem`s from
//! the client and leave as the typed events the command's sink expects.

use skein_client::StreamReceiver;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::harness_events_claude::ClaudeEvent;
use skein_daemon::harness_events_opencode::OpencodeEvent;
use skein_daemon::stream_sink::StreamSink;
use skein_proto::structured::StructuredStreamItem;
use skein_proto::wire::{StreamItem, StreamKind, WireError, decode_json_item, decode_pty_event};

/// The stream kind a sink variant can carry.
pub(super) fn kind_of(stream: &ClientStream) -> StreamKind {
    match stream {
        ClientStream::Unit(_) => StreamKind::Unit,
        ClientStream::Pty(_) => StreamKind::Pty,
        ClientStream::Claude(_) => StreamKind::Claude,
        ClientStream::Opencode(_) => StreamKind::Opencode,
        ClientStream::Structured(_) => StreamKind::Structured,
    }
}

/// Forwards every item to `stream`'s sink, in order. Ends, dropping the
/// receiver (which closes the stream on the daemon), when the stream ends,
/// the sink refuses an item, or an item does not decode (logged once).
pub(super) async fn forward(mut receiver: StreamReceiver, stream: ClientStream) {
    match stream {
        ClientStream::Unit(sink) => {
            pump(&mut receiver, &*sink, decode_json_item::<()>).await;
        }
        ClientStream::Pty(sink) => pump(&mut receiver, &*sink, decode_pty_event).await,
        ClientStream::Claude(sink) => {
            pump(&mut receiver, &*sink, decode_json_item::<ClaudeEvent>).await;
        }
        ClientStream::Opencode(sink) => {
            pump(&mut receiver, &*sink, decode_json_item::<OpencodeEvent>).await;
        }
        ClientStream::Structured(sink) => {
            pump(
                &mut receiver,
                &*sink,
                decode_json_item::<StructuredStreamItem>,
            )
            .await;
        }
    }
}

async fn pump<T: 'static>(
    receiver: &mut StreamReceiver,
    sink: &dyn StreamSink<T>,
    decode: fn(StreamItem) -> Result<T, WireError>,
) {
    while let Some(item) = receiver.recv().await {
        match decode(item) {
            Ok(value) => {
                if sink.send(value).is_err() {
                    return;
                }
            }
            Err(e) => {
                tracing::warn!("socket stream item did not decode, closing the stream: {e}");
                return;
            }
        }
    }
}
