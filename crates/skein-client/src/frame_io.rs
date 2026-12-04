//! Async frame reading and writing over any tokio stream.
//!
//! The daemon has its own copy of this. The duplication is deliberate:
//! `skein-proto` stays free of tokio, and the daemon must not depend on this
//! crate (nor this one on the daemon).

use std::fmt;
use std::io;

use skein_proto::wire::{FrameHeader, FrameKind, HEADER_LEN, WireError};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// One frame read off the stream.
#[derive(Debug)]
pub struct Frame {
    pub header: FrameHeader,
    pub payload: Vec<u8>,
}

/// Why reading a frame failed: the stream, or a protocol violation.
#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    Wire(WireError),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Wire(e) => write!(f, "{e}"),
        }
    }
}

/// Reads one frame. The header is validated (kind known, length within the
/// limit for its kind) before any payload is allocated.
pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Frame, FrameError> {
    let mut head = [0u8; HEADER_LEN];
    r.read_exact(&mut head).await.map_err(FrameError::Io)?;
    let header = FrameHeader::decode(&head).map_err(FrameError::Wire)?;
    let mut payload = vec![0u8; header.len as usize];
    r.read_exact(&mut payload).await.map_err(FrameError::Io)?;
    Ok(Frame { header, payload })
}

/// The bytes of one frame, header first. The caller has checked the length.
pub fn encode_frame(kind: FrameKind, channel: u32, payload: &[u8]) -> Vec<u8> {
    let len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&FrameHeader::new(kind, channel, len).encode());
    out.extend_from_slice(payload);
    out
}

/// Writes already-encoded frame bytes in one call and flushes.
pub async fn write_raw<W: AsyncWrite + Unpin>(w: &mut W, bytes: &[u8]) -> io::Result<()> {
    w.write_all(bytes).await?;
    w.flush().await
}

/// Encodes and writes one frame.
pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    kind: FrameKind,
    channel: u32,
    payload: &[u8],
) -> io::Result<()> {
    write_raw(w, &encode_frame(kind, channel, payload)).await
}
