//! Naming of the host package for this platform (#994), as built by
//! scripts/package-host.sh.

/// The platform label in the package name, or `None` where no host package is
/// built.
pub fn host_label() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-aarch64")
    } else {
        None
    }
}

/// The archive file name of `version` for `label`.
pub fn archive_name(version: &semver::Version, label: &str) -> String {
    format!("skeind-{version}-{label}.tar.gz")
}

#[cfg(test)]
#[path = "package_tests.rs"]
mod tests;
