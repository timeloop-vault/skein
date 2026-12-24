//! The daemon's side of the links it dials to other daemons (#1109, see
//! docs/skeind-p3b-design.md, "D1", "D8", "Link and credential" and
//! "Direction"). `store` is the files, `links` the operations and the state
//! of each link, `dial` the task that holds one connection, `outcome` what a
//! failed or lost connection leads to. `Daemon::build` makes the one
//! [`PeerLinks`], skeind starts it once it serves, `Daemon::shutdown` stops
//! it, and the `peers` requests work on it.

mod dial;
mod links;
mod outcome;
pub mod store;

pub use links::{PeerCallError, PeerLinks};
pub use outcome::Timings;
