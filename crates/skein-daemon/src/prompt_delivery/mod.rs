//! Daemon-side prompt delivery (#733): the pure building blocks for
//! pasting and submitting a prompt into a harness's PTY from the daemon,
//! namely the send gate (the only one; it began as the webview's
//! `canSendPrompt`) and its insert variant, the
//! bytes a paste becomes, and a tracker of the terminal's bracketed-paste
//! mode. Those are pure; `service` is the one worker thread that drives
//! them and `daemon_env` the real environment it reads and writes.

#[cfg(test)]
mod accept_tests;
#[cfg(test)]
mod check_tests;
pub mod context_flow;
pub mod context_nudge;
pub mod core;
pub mod daemon_env;
pub mod env;
pub mod facts;
pub mod gate;
#[cfg(test)]
mod image_delivery_tests;
pub mod images;
#[cfg(test)]
mod images_tests;
pub mod mail;
pub mod mail_nudge;
pub mod mail_retry;
pub mod mail_settle;
pub mod paste;
pub mod runner_pty;
pub mod send;
pub mod service;
#[cfg(test)]
mod service_tests;
pub mod shared;
pub mod structured_port;
#[cfg(test)]
mod structured_tests;
pub mod submit_retry;
pub mod supervisor_facts;
#[cfg(test)]
pub(crate) mod test_support;

pub use self::core::{DeliveryCore, DeliveryEvent, Reply};
pub use daemon_env::{
    DELIVERY_SEAM_EVENT, DaemonEnv, DeliverySeam, MAIL_HELD_EVENT, MailHeld, PtyPort,
};
pub use env::{ContextSettings, DeliveryEnv, DraftState, UnreadMail};
pub use facts::{GateFacts, PhaseFacts};
pub use gate::{GateMode, Refusal, RefusalCode, at_safe_stopping_point, can_insert, can_send};
pub use paste::{SUBMIT, paste_bytes};
pub use runner_pty::RunnerPty;
pub use send::{SendEvent, SendOpts, SendStart, Sender};
pub use service::{DeliveryHandle, DeliveryService, event_for_notice};
pub use shared::Shared;
pub use structured_port::{NoStructured, StructuredPort};
