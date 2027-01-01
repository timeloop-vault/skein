//! The Skein tray helper (D4 of docs/skeind-p2b-design.md).
//!
//! A small process that is a `client_kind: tray` client of the `skeind`
//! daemon. It owns only the notification-area icon and its menu: the menu
//! model is pure (`menu`), the launch arguments are parsed by hand (`args`)
//! and the link that raises the app is built in `link`. Which OS notifications
//! the helper owes is decided in `notices`.

pub mod args;
pub mod instance_lock;
pub mod launch;
pub mod link;
pub mod logging;
pub mod menu;
pub mod notices;
pub mod session;
pub mod state;
