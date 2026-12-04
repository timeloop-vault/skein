use super::error::WireError;

/// Header length: kind (1), channel (4), payload length (4), big-endian.
pub const HEADER_LEN: usize = 9;
/// The longest payload of any frame but a hello: 64 MiB.
pub const MAX_FRAME_LEN: u32 = 64 * 1024 * 1024;
/// The longest payload of a `Hello` or `HelloReply`: 64 KiB.
pub const MAX_HELLO_LEN: u32 = 64 * 1024;

/// What a frame carries. Frozen across versions: the header and kinds
/// `0x01`/`0x02`. Kinds `0x20` and above came with #796 (protocol version 2), and
/// kinds `0x40`-`0x42` came with #797 (protocol version 4): an older peer reads them as an
/// unknown kind, a protocol error, hence the version bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameKind {
    /// Client to daemon, JSON, channel 0.
    Hello = 0x01,
    /// Daemon to client, JSON, channel 0.
    HelloReply = 0x02,
    /// Client to daemon, JSON `Request`; channel is the client's request id.
    Request = 0x10,
    /// Daemon to client, JSON envelope; same channel as the request.
    ResponseJson = 0x11,
    /// Daemon to client, the raw `Reply::Bytes` payload; same channel.
    ResponseBytes = 0x12,
    /// Client to daemon, JSON `Request`; channel is the request id. The
    /// daemon runs it synchronously, in arrival order, before reading the
    /// next frame, and answers with `ResponseJson` / `ResponseBytes`.
    RequestNow = 0x20,
    /// Daemon to client, one stream item as JSON; channel is the id of the
    /// request that opened the stream.
    StreamJson = 0x21,
    /// Daemon to client, one stream item as raw bytes (PTY output: no
    /// base64, no JSON); same channel.
    StreamBytes = 0x22,
    /// Daemon to client, empty; same channel. Exactly one per stream and
    /// the last frame on that channel; the id is free again after it.
    StreamEnd = 0x23,
    /// Client to daemon, empty; channel is the stream's id. The client
    /// stops listening; the daemon answers with `StreamEnd`.
    StreamClose = 0x24,
    /// Client to daemon, JSON `Subscribe`; channel is a fresh request id.
    /// Answered with `ResponseJson` `{"ok": <Replay>}`, after which the
    /// channel is a stream of `Event` frames until `StreamClose` /
    /// `StreamEnd`.
    Subscribe = 0x30,
    /// Daemon to client, JSON `LoggedEvent`; channel is the subscribe's id.
    Event = 0x31,
    /// Daemon to client, JSON `ClientCall`; channel is a daemon-allocated,
    /// non-zero call id. The client answers with `ClientReplyJson` or
    /// `ClientReplyBytes` on the same channel.
    ClientCall = 0x40,
    /// Client to daemon, JSON envelope as for `ResponseJson`; same channel
    /// as the call.
    ClientReplyJson = 0x41,
    /// Client to daemon, raw bytes (a PNG for a capture); same channel as
    /// the call.
    ClientReplyBytes = 0x42,
}

impl TryFrom<u8> for FrameKind {
    type Error = WireError;

    fn try_from(v: u8) -> Result<Self, WireError> {
        match v {
            0x01 => Ok(Self::Hello),
            0x02 => Ok(Self::HelloReply),
            0x10 => Ok(Self::Request),
            0x11 => Ok(Self::ResponseJson),
            0x12 => Ok(Self::ResponseBytes),
            0x20 => Ok(Self::RequestNow),
            0x21 => Ok(Self::StreamJson),
            0x22 => Ok(Self::StreamBytes),
            0x23 => Ok(Self::StreamEnd),
            0x24 => Ok(Self::StreamClose),
            0x30 => Ok(Self::Subscribe),
            0x31 => Ok(Self::Event),
            0x40 => Ok(Self::ClientCall),
            0x41 => Ok(Self::ClientReplyJson),
            0x42 => Ok(Self::ClientReplyBytes),
            other => Err(WireError::UnknownKind(other)),
        }
    }
}

impl FrameKind {
    /// The longest payload this kind may carry.
    #[must_use]
    pub fn max_len(self) -> u32 {
        match self {
            Self::Hello | Self::HelloReply => MAX_HELLO_LEN,
            _ => MAX_FRAME_LEN,
        }
    }
}

/// A decoded frame header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub kind: FrameKind,
    pub channel: u32,
    pub len: u32,
}

impl FrameHeader {
    #[must_use]
    pub fn new(kind: FrameKind, channel: u32, len: u32) -> Self {
        Self { kind, channel, len }
    }

    /// The nine header bytes.
    #[must_use]
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0] = self.kind as u8;
        b[1..5].copy_from_slice(&self.channel.to_be_bytes());
        b[5..9].copy_from_slice(&self.len.to_be_bytes());
        b
    }

    /// Decodes and validates a header: the kind must be known and the length
    /// within the limit for that kind.
    ///
    /// # Errors
    /// `UnknownKind` or `FrameTooLong`.
    pub fn decode(b: &[u8; HEADER_LEN]) -> Result<Self, WireError> {
        let kind = FrameKind::try_from(b[0])?;
        let channel = u32::from_be_bytes([b[1], b[2], b[3], b[4]]);
        let len = u32::from_be_bytes([b[5], b[6], b[7], b[8]]);
        let limit = kind.max_len();
        if len > limit {
            return Err(WireError::FrameTooLong { kind, len, limit });
        }
        Ok(Self { kind, channel, len })
    }
}
