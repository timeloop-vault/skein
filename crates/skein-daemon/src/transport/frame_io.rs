//! Reading and writing wire frames (#795) over any async byte stream.

use std::io;

use skein_proto::wire::{FrameHeader, FrameKind, HEADER_LEN};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Reads one frame. `None` is a clean EOF at a frame boundary; an EOF inside
/// a frame is `UnexpectedEof` and a protocol violation (unknown kind, a
/// payload over the limit for its kind) is `InvalidData`.
pub(super) async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> io::Result<Option<(FrameHeader, Vec<u8>)>> {
    let mut head = [0u8; HEADER_LEN];
    let mut filled = 0;
    while filled < HEADER_LEN {
        let n = reader.read(&mut head[filled..]).await?;
        if n == 0 {
            return if filled == 0 {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        filled += n;
    }
    let header = FrameHeader::decode(&head)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    // The length was validated against the kind's limit above.
    let mut payload = vec![0u8; header.len as usize];
    reader.read_exact(&mut payload).await?;
    Ok(Some((header, payload)))
}

/// Writes one frame and flushes it.
pub(super) async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    kind: FrameKind,
    channel: u32,
    payload: &[u8],
) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame payload too long"))?;
    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(&FrameHeader::new(kind, channel, len).encode());
    buf.extend_from_slice(payload);
    writer.write_all(&buf).await?;
    writer.flush().await
}
