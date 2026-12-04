//! The socket wire contract (#795): frame header, hello messages, the
//! response envelope and endpoint naming. Pure and synchronous; reading and
//! writing frames over a transport is the other crates' job.
//!
//! Kinds `0x20` and above are reserved for #796 (events, PTY channels).

pub mod endpoint;
pub mod error;
pub mod frame;
pub mod hello;
pub mod response;

pub use endpoint::Endpoint;
pub use error::WireError;
pub use frame::{FrameHeader, FrameKind, HEADER_LEN, MAX_FRAME_LEN, MAX_HELLO_LEN};
pub use hello::{
    Capability, ClientKind, Hello, HelloReply, ProtoVersionProbe, parse_hello, parse_hello_reply,
    peek_proto_version, refused_message, refused_reply,
};
pub use response::{decode_response, encode_response};

#[cfg(test)]
mod tests;
