//! The words of `skeind update` (#994). No message carries key material.

pub const UNSUPPORTED_HOST: &str = "skeind update supports Linux x86_64 and macOS arm64 hosts; update by hand as docs/skeind-host.md describes";
pub const NO_KEY: &str = "this build has no update key";
pub const NOT_INSTALLED: &str = "this skeind was not installed from the host package; update the app instead, or see docs/skeind-host.md";
pub const DOES_NOT_RUN: &str = "the new skeind does not run on this host; nothing was changed";
pub const NO_DAEMON_CAME_BACK: &str = "skeind {} is installed, but no daemon came back within 60 s; if no service manager runs skeind here, start it yourself";

pub const ANOTHER_UPDATE: &str = "another skeind update is running here";

pub fn up_to_date(own: &str) -> String {
    format!("skeind {own} is up to date")
}

/// The up-to-date line for the installed binary; says so when the running
/// daemon is a different build (build metadata ignored).
pub fn up_to_date_for(installed: &str, daemon: &str) -> String {
    let core = |s: &str| s.split('+').next().unwrap_or_default().to_owned();
    if core(installed) == core(daemon) {
        up_to_date(installed)
    } else {
        format!(
            "skeind {installed} is installed but the running daemon is {daemon}; restart the service to finish"
        )
    }
}

/// A package that failed verification. The error already says nothing was
/// changed.
pub fn verification_failed(e: &crate::update::verify::VerifyError) -> String {
    format!("the package failed verification: {e}")
}

pub fn stop_failed(target: &semver::Version, cause: &str) -> String {
    format!(
        "skeind {target} is installed, but the daemon could not be stopped ({cause}); restarting the service finishes the update"
    )
}

pub fn downgrade(target: &semver::Version, own: &str) -> String {
    format!(
        "the newest release {target} is older than this skeind {own}; pass --version {target} to install it anyway"
    )
}

pub fn installed(target: &semver::Version) -> String {
    format!(
        "installed skeind {target}; stopping the daemon so it restarts (running harnesses stop, conversations resume)"
    )
}

pub fn gone_meanwhile(target: &semver::Version) -> String {
    format!(
        "skeind {target} is installed; the daemon went away meanwhile, so start it to run the new version"
    )
}

pub fn running(target: &semver::Version) -> String {
    format!("skeind {target} is running")
}

/// The daemon that answers speaks another protocol version than this
/// (old) skeind; the refusal carries its protocol version, not its build.
pub fn other_protocol(target: &semver::Version, daemon: u32) -> String {
    format!(
        "skeind {target} is installed and a daemon speaking another protocol version (protocol {daemon}) answers"
    )
}

pub fn no_daemon_came_back(target: &semver::Version) -> String {
    NO_DAEMON_CAME_BACK.replace("{}", &target.to_string())
}

pub fn wrong_version(target: &semver::Version, found: &str) -> String {
    format!(
        "skeind {target} is installed, but the daemon that came back is {found}; check the service manager's unit"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::verify::VerifyError;

    #[test]
    fn a_refused_package_says_nothing_was_changed_once() {
        let found = || "x".to_owned();
        for e in [
            VerifyError::NoKey,
            VerifyError::BadKey,
            VerifyError::BadSignatureFile,
            VerifyError::BadSignature,
            VerifyError::WrongFile { found: found() },
            VerifyError::NoVersion,
            VerifyError::WrongVersion { found: found() },
        ] {
            let m = verification_failed(&e);
            assert_eq!(m.matches("nothing was changed").count(), 1, "{m}");
            assert!(m.starts_with("the package failed verification: "), "{m}");
        }
    }

    #[test]
    fn up_to_date_names_a_daemon_that_differs() {
        assert_eq!(
            up_to_date_for("1.1.0+abc", "1.1.0+def"),
            "skeind 1.1.0+abc is up to date"
        );
        assert_eq!(
            up_to_date_for("1.1.0", "1.0.0"),
            "skeind 1.1.0 is installed but the running daemon is 1.0.0; restart the service to finish"
        );
    }

    #[test]
    fn a_failed_stop_says_the_new_version_is_installed() {
        let m = stop_failed(
            &semver::Version::new(1, 1, 0),
            "the daemon did not answer in time",
        );
        assert!(
            m.contains("1.1.0 is installed") && m.contains("could not be stopped"),
            "{m}"
        );
        assert!(
            m.ends_with("restarting the service finishes the update"),
            "{m}"
        );
    }
}
