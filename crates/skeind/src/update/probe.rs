//! The one execution of a downloaded binary (#994): `<staged>/skeind
//! --version`, with a time limit.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::messages::DOES_NOT_RUN;

const LIMIT: Duration = Duration::from_secs(10);

/// Runs `skeind` (staged, already verified) with `--version`. It must exit 0
/// within the limit and print `target`.
pub fn staged_runs(skeind: &Path, target: &semver::Version) -> Result<(), String> {
    let mut child = Command::new(skeind)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| DOES_NOT_RUN.to_owned())?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(DOES_NOT_RUN.to_owned());
            }
        }
    };
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.by_ref().take(4096).read_to_string(&mut text);
    }
    if status.success() && names_version(&text, &target.to_string()) {
        Ok(())
    } else {
        Err(DOES_NOT_RUN.to_owned())
    }
}

/// Whether a whitespace-separated token of `output` is exactly `version`,
/// ignoring build metadata (`1.2.3+abc` names `1.2.3`).
fn names_version(output: &str, version: &str) -> bool {
    output
        .split_whitespace()
        .any(|t| t.split('+').next() == Some(version))
}

#[cfg(test)]
mod tests {
    use super::names_version;

    #[test]
    fn a_version_must_match_a_whole_token() {
        assert!(names_version("skeind 0.5.1\n", "0.5.1"));
        assert!(names_version("0.5.1", "0.5.1"));
        assert!(!names_version("skeind 0.5.12\n", "0.5.1"));
        assert!(!names_version("skeind v0.5.1", "0.5.1"));
        assert!(names_version("skeind 0.5.1+abc1234", "0.5.1"));
        assert!(!names_version("", "0.5.1"));
    }
}
