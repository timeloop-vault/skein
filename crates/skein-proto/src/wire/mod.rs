//! The socket wire contract (#795): frame header, hello messages, the
//! response envelope and endpoint naming. Pure and synchronous; reading and
//! writing frames over a transport is the other crates' job.
//!
//! Kinds `0x40` (#797) carry calls the daemon makes of a client; see
//! `client_call`.
//!
//! Kinds `0x20` and above (#796) carry synchronous requests, per-call
//! streams (PTY output, adapter events) and the event subscription; their
//! payload types and codecs are in `stream`.

pub mod client_call;
pub mod endpoint;
pub mod error;
pub mod frame;
pub mod hello;
pub mod response;
pub mod stream;

pub use client_call::{
    CLIENT_DROPPED_CALL, CLIENT_NO_WINDOW, CLIENT_NOT_ANSWERING, CaptureRect, ClientCall,
    agent_capability, decode_client_reply, encode_client_reply, png_size,
};
pub use endpoint::{Endpoint, RemoteEndpoint};
pub use error::WireError;
pub use frame::{FrameHeader, FrameKind, HEADER_LEN, MAX_FRAME_LEN, MAX_HELLO_LEN};
pub use hello::{
    Capability, ClientKind, Hello, HelloReply, HostOs, ProtoVersionProbe, parse_hello,
    parse_hello_reply, peek_proto_version, refused_message, refused_reply,
};
pub use response::{decode_response, encode_response};
pub use stream::{
    StreamItem, StreamKind, Subscribe, decode_json_item, decode_pty_event, encode_json_item,
    encode_pty_event,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_client_call;
#[cfg(test)]
mod tests_peer;
#[cfg(test)]
mod tests_stream;
