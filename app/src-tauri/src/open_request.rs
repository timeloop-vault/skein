//! Opening a folder in Skein from outside it (epic #255): `skein .` in
//! a terminal, a `<scheme>://open?path=…` link, or a second launch of
//! the app with a path. Every door funnels into one pending slot and
//! one resolver, so they cannot disagree about which room a folder
//! means.
//!
//! **Delivery** copies the notification-click shape in `os_notify.rs`
//! (#155/#294): the request lands in a latest-wins slot, the window
//! comes to the front, and the frontend gets a payload-less poke. The
//! frontend reads the slot through [`open_request_take`] — on the poke
//! once rooms have loaded, and once right after hydrate, which is how a
//! path handed to a cold launch survives the webview not existing yet.
//!
//! **Resolution** happens at take time, not arrival time, so it sees
//! the rooms as they are when the frontend acts. It runs over the
//! stored rooms with the same matcher `find_rooms_for_path` (#354) uses
//! (`room_paths`), after canonicalizing *both* sides: the shell hands
//! over whatever spelling of the path it has, symlinks and all, and a
//! room may have been created through a different one.
//!
//! **Single instance is the prerequisite**, and not only for this. A
//! second Skein on the same `skein.db` would hold its own room store and
//! overwrite the first one's rows without seeing its changes, and
//! revoke every agent-API token at boot. `tauri-plugin-single-instance`
//! turns a second launch into a call to [`from_second_instance`] in the
//! running process and exits the new one before it opens anything.

mod argv;
mod arrival;
mod commands;
mod link;
mod resolve;
mod slot;
mod take;

pub(crate) use arrival::{from_second_instance, init};
pub use commands::*;
pub(crate) use link::configured_schemes;
#[cfg(test)]
pub(crate) use link::{LinkAction, link_action};

/// The poke. No payload — see the module doc.
pub(crate) const OPEN_REQUEST_EVENT: &str = "skein://open-request";

#[cfg(test)]
mod tests;
