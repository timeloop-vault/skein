//! The decisions of `skeind update` (#994) about what a connect or a probe
//! after the stop means. Pure, so they are tested without a daemon.

use semver::Version;
use skein_client::ConnectError;

/// What a failed connect means.
#[derive(Debug, PartialEq, Eq)]
pub enum Reach {
    /// Nothing is listening at the endpoint.
    WentAway,
    /// A daemon answered and refused the hello for its protocol version.
    ProtocolMismatch { daemon: u32 },
    /// Anything else.
    Other,
}

/// Sorts a failed connect.
pub fn classify(e: &ConnectError) -> Reach {
    match e {
        ConnectError::NotRunning => Reach::WentAway,
        ConnectError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => Reach::WentAway,
        ConnectError::VersionMismatch { daemon, .. } => Reach::ProtocolMismatch { daemon: *daemon },
        _ => Reach::Other,
    }
}

/// One probe of the endpoint while waiting for the new daemon.
#[derive(Debug, PartialEq, Eq)]
pub enum Probe {
    /// A daemon answered a status request.
    Answers { build: String, instance: String },
    /// Nothing listens.
    Nothing,
    /// A daemon refused the hello for its protocol version.
    Mismatch { daemon: u32 },
    /// Any other failure.
    Failed,
}

/// What a probe settles.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Keep waiting.
    Wait,
    /// The new daemon runs the target build.
    Running,
    /// A new daemon runs another build.
    WrongVersion(String),
    /// A daemon with another protocol version answers.
    OtherProtocol { daemon: u32 },
}

/// Whether a daemon's build string is `target` (build metadata ignored).
pub fn is_target(build: &str, target: &Version) -> bool {
    Version::parse(build).is_ok_and(|mut v| {
        v.build = semver::BuildMetadata::EMPTY;
        v == *target
    })
}

/// What one probe means once the old daemon was told to stop.
pub fn judge(probe: &Probe, old_instance: &str, target: &Version) -> Verdict {
    match probe {
        Probe::Answers { build, instance } if instance != old_instance => {
            if is_target(build, target) {
                Verdict::Running
            } else {
                Verdict::WrongVersion(build.clone())
            }
        }
        Probe::Mismatch { daemon } => Verdict::OtherProtocol { daemon: *daemon },
        _ => Verdict::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    fn target() -> Version {
        Version::new(1, 1, 0)
    }

    fn answers(build: &str, instance: &str) -> Probe {
        Probe::Answers {
            build: build.to_owned(),
            instance: instance.to_owned(),
        }
    }

    /// The first probe that settles, as the wait loop takes it.
    fn first_settled(probes: &[Probe]) -> Verdict {
        probes
            .iter()
            .map(|p| judge(p, "old", &target()))
            .find(|v| *v != Verdict::Wait)
            .unwrap_or(Verdict::Wait)
    }

    #[test]
    fn connect_errors_are_sorted() {
        let mismatch = ConnectError::VersionMismatch {
            client: 14,
            daemon: 15,
            message: "refused".to_owned(),
        };
        let table = [
            (ConnectError::NotRunning, Reach::WentAway),
            (
                ConnectError::Io(io::Error::from(io::ErrorKind::NotFound)),
                Reach::WentAway,
            ),
            (mismatch, Reach::ProtocolMismatch { daemon: 15 }),
            (
                ConnectError::Io(io::Error::from(io::ErrorKind::PermissionDenied)),
                Reach::Other,
            ),
            (ConnectError::NotOwner, Reach::Other),
            (ConnectError::Protocol("x".to_owned()), Reach::Other),
            (ConnectError::Timeout, Reach::Other),
        ];
        for (e, want) in table {
            assert_eq!(classify(&e), want, "{e:?}");
        }
    }

    #[test]
    fn the_old_instance_and_silence_keep_the_wait_going() {
        let probes = vec![
            answers("1.0.0", "old"),
            Probe::Nothing,
            Probe::Failed,
            Probe::Nothing,
        ];
        assert_eq!(first_settled(&probes), Verdict::Wait);
    }

    #[test]
    fn a_protocol_mismatch_after_the_old_one_went_is_success() {
        let probes = vec![
            answers("1.0.0", "old"),
            Probe::Nothing,
            Probe::Mismatch { daemon: 15 },
        ];
        assert_eq!(
            first_settled(&probes),
            Verdict::OtherProtocol { daemon: 15 }
        );
    }

    #[test]
    fn a_new_instance_is_judged_by_its_build() {
        assert_eq!(
            first_settled(&[Probe::Nothing, answers("1.1.0+abc", "new")]),
            Verdict::Running
        );
        assert_eq!(
            first_settled(&[answers("1.0.0", "new")]),
            Verdict::WrongVersion("1.0.0".to_owned())
        );
    }
}
