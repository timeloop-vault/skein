//! `skeind update` (#994): replaces a host's skeind with a newer signed host
//! package. Design: docs/skeind-p3-design.md, "Version skew and updating a
//! host". This module holds the pieces: the signature check, unpacking and the
//! replace.
//!
//! Staging and replace order: the package is unpacked into `.update-staging`
//! inside the install directory (same filesystem, so renames are atomic). The
//! replace moves `harness-config` and `units` aside as `.old` and the staged
//! ones in, then renames the staged `skeind` over the installed one as the
//! last step, so `skeind` is never missing. A failure puts the directories
//! back; a crash leaves `.old` copies that `recover` repairs on the next run.

mod fetch;
mod guard;
mod install;
mod messages;
mod package;
mod probe;
mod run;
mod unpack;
mod verify;
mod version;
mod wait;

/// The public key packages are verified against: the app's updater key
/// (standard base64 of the minisign `.pub` text), embedded by `build.rs`.
/// Empty when the build found none. There is no run-time override.
pub const PUBKEY: &str = env!("SKEIN_UPDATE_PUBKEY");

pub use run::run;
