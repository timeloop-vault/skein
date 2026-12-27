//! The building blocks of mail between linked daemons (#1111, see
//! docs/skeind-p3b-design.md, "Store-and-forward mail"). `directory` says who
//! is linked and what to call them, `transport` carries one request to a peer
//! over whichever side's connection is up, `outcome` says what the answer
//! means for a queued message, `router` queues the sender's mail and
//! delivers it, `receive` stores what a linked daemon delivers here, and
//! `wiring` puts the pieces into a daemon.

mod directory;
mod outcome;
mod receive;
mod router;
mod transport;
mod wiring;

pub use directory::PeerDirectory;
pub use outcome::{Attempt, FINAL_CODES};
pub(crate) use receive::{Delivery, Origin, receive};
pub use router::{MailRouter, NewSend, SendError, SendOutcome, Timings};
pub use transport::{LinkedTransport, PeerMailTransport};
pub(crate) use wiring::wire;
