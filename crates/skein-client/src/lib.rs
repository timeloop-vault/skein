//! The connecting side of skeind's local socket (#795).
//!
//! `Client::connect` opens the endpoint, does the hello handshake and then
//! multiplexes requests over the one connection by channel id. Depends on
//! `skein-proto` only, never on `skein-daemon`.

mod client;
mod connect;
mod error;
mod frame_io;

pub use client::Client;
pub use error::ConnectError;
