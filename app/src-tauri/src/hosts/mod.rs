//! Remote hosts (#987): the pure pieces. The host list (`hosts.json`, no
//! secrets), the OS-keychain seam for device tokens, and the error shape the
//! commands step returns to the webview. Nothing here touches Tauri.
//!
//! The device token is a secret: it lives only in the OS keychain, keyed by
//! daemon id, and never in a file, a log line or a `Debug` output.

pub(crate) mod app;
pub(crate) mod keychain;
mod link;
pub(crate) mod model;
pub(crate) mod pair_error;
pub(crate) mod peers;
pub(crate) mod service;
pub(crate) mod store;

#[cfg(test)]
mod service_tests;
#[cfg(test)]
mod tests;
