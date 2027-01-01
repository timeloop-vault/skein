//! Safe functions over the Win32 calls an owner-only Windows named pipe
//! needs (#795).
//!
//! skeind's local socket on Windows is a named pipe whose only
//! authentication is its ACL: a pipe other users can open is an open door
//! to every harness. `skein-daemon` and `skein-client` forbid `unsafe`, so
//! the raw security-descriptor and token work lives here, as it does for
//! `skein-procprio` and `skein-winnotify`.
//!
//! The crate is empty on other OSes; Unix socket permissions are handled
//! with std elsewhere.

#[cfg(windows)]
mod acl;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use acl::{dir_is_private, file_is_owner_only};
#[cfg(windows)]
pub use win::{
    create_owner_only_file, create_server, current_user_sid, pipe_dacl_sddl,
    pipe_owner_is_current_user,
};

#[cfg(all(windows, test))]
mod tests;
#[cfg(all(windows, test))]
mod tests_acl;
