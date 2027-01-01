//! Frame fan-out for the daemon-owned terminal (#760, T-3): the pure frame
//! scheduler that decides when to cut a frame from the engine, and the
//! per-PTY hub that owns the engine and its viewers. Every PTY has a hub.
//! Design:
//! `docs/skeind-terminal-design.md`, "The frame" and "T4".

pub(crate) mod attach_id;
mod driver;
mod hub;
mod scheduler;
mod state;
#[cfg(test)]
mod test_support;

#[cfg(test)]
mod driver_tests;
#[cfg(test)]
mod hub_focus_tests;
#[cfg(test)]
mod hub_notice_tests;
#[cfg(test)]
mod hub_reattach_tests;
#[cfg(test)]
mod hub_screen_tests;
#[cfg(test)]
mod hub_size_tests;
#[cfg(test)]
mod hub_tests;

pub(in crate::pty) use driver::HubDriver;
pub use hub::{FrameHub, HubIo};
pub(in crate::pty) use scheduler::run_frame_scheduler;
