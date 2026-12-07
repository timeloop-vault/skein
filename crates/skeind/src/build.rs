//! Build-time version and commit, the same values the app reports (its
//! `build_info.rs`): `build.rs` emits them from `SKEIN_BUILD_VERSION` /
//! `SKEIN_BUILD_COMMIT`, else git. `CARGO_PKG_VERSION` is a placeholder.

/// The version this binary was built as, e.g. `0.4.2-dev+abc1234`. It is the
/// `build` string of the hello reply.
pub const VERSION: &str = env!("SKEIN_VERSION");

const COMMIT: &str = env!("SKEIN_COMMIT");

/// The short commit this binary was built from, when known.
pub fn commit() -> Option<&'static str> {
    if COMMIT.is_empty() {
        None
    } else {
        Some(COMMIT)
    }
}
