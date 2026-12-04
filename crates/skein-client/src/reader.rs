//! The reader task: routes every frame the daemon sends by channel.

use skein_proto::LoggedEvent;
use skein_proto::wire::{FrameKind, StreamItem, decode_response};
use tokio::io::AsyncRead;

use crate::frame_io::{FrameError, read_frame};
use crate::state::Shared;

/// Reads until the stream ends or the daemon breaks the protocol.
pub async fn read_loop<R: AsyncRead + Unpin>(r: &mut R, shared: &Shared) {
    loop {
        let frame = match read_frame(r).await {
            Ok(f) => f,
            Err(FrameError::Io(e)) => {
                tracing::debug!("skeind connection ended: {e}");
                return;
            }
            Err(FrameError::Wire(e)) => {
                tracing::warn!("skeind protocol error: {e}");
                return;
            }
        };
        let channel = frame.header.channel;
        match frame.header.kind {
            kind @ (FrameKind::ResponseJson | FrameKind::ResponseBytes) => {
                let response = decode_response(kind, &frame.payload)
                    .unwrap_or_else(|e| Err(format!("undecodable response: {e}")));
                shared.complete(channel, response);
            }
            FrameKind::StreamJson => {
                shared.route_item(channel, StreamItem::Json(frame.payload));
            }
            FrameKind::StreamBytes => {
                shared.route_item(channel, StreamItem::Bytes(frame.payload));
            }
            FrameKind::StreamEnd => shared.end_stream(channel),
            FrameKind::Event => match serde_json::from_slice::<LoggedEvent>(&frame.payload) {
                Ok(event) => shared.route_event(channel, event),
                Err(e) => tracing::warn!("undecodable event on channel {channel}: {e}"),
            },
            // Client-to-daemon kinds (and the hello, long done) are never
            // valid from the daemon.
            other @ (FrameKind::Hello
            | FrameKind::HelloReply
            | FrameKind::Request
            | FrameKind::RequestNow
            | FrameKind::StreamClose
            | FrameKind::Subscribe) => {
                tracing::warn!("unexpected {other:?} frame from skeind, closing");
                return;
            }
        }
    }
}
