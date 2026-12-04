//! The connecting side of skeind's local socket (#795, #796).
//!
//! `Client::connect` opens the endpoint, does the hello handshake and then
//! multiplexes requests over the one connection by channel id. Besides plain
//! requests it carries per-call streams (`request_stream`), the ordered
//! `RequestNow` form, and the event subscription (`subscribe`). Depends on
//! `skein-proto` only, never on `skein-daemon`.

mod calls;
mod client;
mod connect;
mod error;
mod frame_io;
mod reader;
mod state;
mod streams;
mod subscribe;
#[cfg(test)]
mod tests;

pub use calls::{CallReceiver, IncomingCall};
pub use client::Client;
pub use error::ConnectError;
pub use streams::StreamReceiver;
pub use subscribe::EventReceiver;
