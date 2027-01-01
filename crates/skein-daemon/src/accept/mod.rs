//! Accepting connections from other machines as a setting of this daemon
//! (#1208, docs/skeind-one-per-machine-design.md O8, O9, O12). Off by default.
//! No listener opens while [`platform::listen_refusal`] refuses.

pub mod net;
pub mod platform;
mod root;
pub mod service;
pub mod settings;
#[cfg(test)]
mod tests;

pub use service::{AcceptChange, AcceptDeps, AcceptService, ListenCheck, StartListen};
