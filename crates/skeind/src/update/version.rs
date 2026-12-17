//! Version rules of `skeind update` (#994): what text names a version, and
//! whether installing it is a change worth making.

use semver::Version;

/// Parses a version as typed or as a release tag: one leading `v` is
/// stripped, build metadata is refused.
pub fn normalize(text: &str) -> Result<Version, String> {
    let bare = text.strip_prefix('v').unwrap_or(text);
    let version = Version::parse(bare)
        .map_err(|e| format!("'{text}' is not a version ({e}); nothing was changed"))?;
    if !version.build.is_empty() {
        return Err(format!(
            "'{text}' has build metadata, which a release never carries; nothing was changed"
        ));
    }
    Ok(version)
}

/// What to do about a target version.
#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Install,
    UpToDate,
    Downgrade,
}

/// Compares the running version with `target`. An `explicit` target is always
/// installed. A `current` that is not semver gives `Install`; its build
/// metadata (a dev build's commit) is ignored.
pub fn decide(current: &str, target: &Version, explicit: bool) -> Decision {
    if explicit {
        return Decision::Install;
    }
    let Ok(mut current) = Version::parse(current) else {
        return Decision::Install;
    };
    current.build = semver::BuildMetadata::EMPTY;
    match target.cmp_precedence(&current) {
        std::cmp::Ordering::Equal => Decision::UpToDate,
        std::cmp::Ordering::Less => Decision::Downgrade,
        std::cmp::Ordering::Greater => Decision::Install,
    }
}

#[cfg(test)]
#[path = "version_tests.rs"]
mod tests;
