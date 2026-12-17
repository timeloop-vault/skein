//! `skeind update` (#994): the order of the command. Nothing is downloaded
//! before the checks that need no network; nothing downloaded is trusted
//! before its signature verified, and nothing is run before that.

use std::path::Path;
use std::time::Duration;

use semver::Version;
use skein_proto::Request;
use skein_proto::request::DaemonRequest;

use super::PUBKEY;
use super::fetch::{DEFAULT_BASE, Fetcher};
use super::guard::{exe_dir, prepare};
use super::install::{replace, staging_path};
use super::messages as msg;
use super::package::{archive_name, host_label};
use super::probe::staged_runs;
use super::unpack::unpack;
use super::verify::verify_package;
use super::version::{Decision, decide, normalize};
use super::wait::{Probe, Reach, Verdict, classify, judge};
use crate::cli::{
    CliError, Conn, REQUEST_TIMEOUT, connect, connect_message, connect_typed, refusal,
};

/// The environment variable that overrides the release base URL.
const URL_ENV: &str = "SKEIND_UPDATE_URL";
const WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_secs(1);

/// What `apply` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    Installed(Version),
}

/// Everything `apply` needs, so it runs without a daemon.
pub struct Inputs<'a> {
    pub install_dir: &'a Path,
    pub base: &'a str,
    pub pubkey: &'a str,
    pub own_version: &'a str,
    pub label: &'a str,
    pub requested: Option<&'a str>,
}

/// Prints one progress line; a closed stdout is not an error here.
fn say(line: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Target selection, download, verify, unpack, the run check and replace.
/// `runs` is the check that the staged binary runs and reports the target.
pub async fn apply(
    i: &Inputs<'_>,
    runs: &dyn Fn(&Path, &Version) -> Result<(), String>,
) -> Result<Outcome, String> {
    let fetcher = Fetcher::new(i.base)?;
    let target = if let Some(text) = i.requested {
        normalize(text)?
    } else {
        say("checking for the newest release");
        normalize(&fetcher.latest_version().await?)?
    };
    match decide(i.own_version, &target, i.requested.is_some()) {
        Decision::UpToDate => return Ok(Outcome::UpToDate),
        Decision::Downgrade => return Err(msg::downgrade(&target, i.own_version)),
        Decision::Install => {}
    }
    let name = archive_name(&target, i.label);
    say(&format!("downloading {name}"));
    let package = fetcher.package(&target, &name).await?;
    verify_package(
        i.pubkey,
        &package.archive,
        &package.signature,
        &name,
        &target.to_string(),
    )
    .map_err(|e| msg::verification_failed(&e))?;
    say("verified the signature");
    let staging = staging_path(i.install_dir);
    let top = name.strip_suffix(".tar.gz").unwrap_or(&name);
    let staged = unpack(&package.archive, top, &staging)?;
    // The first and only execution of anything downloaded: after the
    // signature verified and the archive unpacked safely.
    let result =
        runs(&staged.join("skeind"), &target).and_then(|()| replace(i.install_dir, &staged));
    let _ = std::fs::remove_dir_all(&staging);
    result?;
    Ok(Outcome::Installed(target))
}

/// The daemon's build and instance id, after one `status` request.
async fn probe_daemon(conn: &Conn) -> Result<(String, String), String> {
    let client = connect(conn).await?;
    tokio::time::timeout(
        REQUEST_TIMEOUT,
        client.request(Request::Daemon(DaemonRequest::Status)),
    )
    .await
    .map_err(|_| "the daemon did not answer in time".to_owned())?
    .map_err(|e| refusal(&e))?;
    Ok((client.build().to_owned(), client.instance_id().to_owned()))
}

/// One probe while waiting for the new daemon.
async fn probe_once(conn: &Conn) -> Probe {
    let client = match connect_typed(conn).await {
        Ok(client) => client,
        Err(e) => {
            return match classify(&e) {
                Reach::WentAway => Probe::Nothing,
                Reach::ProtocolMismatch { daemon } => Probe::Mismatch { daemon },
                Reach::Other => Probe::Failed,
            };
        }
    };
    let status = tokio::time::timeout(
        REQUEST_TIMEOUT,
        client.request(Request::Daemon(DaemonRequest::Status)),
    )
    .await;
    match status {
        Ok(Ok(_)) => Probe::Answers {
            build: client.build().to_owned(),
            instance: client.instance_id().to_owned(),
        },
        _ => Probe::Failed,
    }
}

/// Asks the daemon to stop; `false` when nothing listens any more. Any
/// other failure to reach it is an error.
async fn stop_daemon(conn: &Conn) -> Result<bool, String> {
    let client = match connect_typed(conn).await {
        Ok(client) => client,
        Err(e) if classify(&e) == Reach::WentAway => return Ok(false),
        Err(e) => {
            return Err(format!(
                "it could not be reached: {}",
                connect_message(&e, conn)
            ));
        }
    };
    tokio::time::timeout(
        REQUEST_TIMEOUT,
        client.request(Request::Daemon(DaemonRequest::Stop)),
    )
    .await
    .map_err(|_| "the daemon did not answer in time".to_owned())?
    .map_err(|e| refusal(&e))?;
    Ok(true)
}

/// Runs the command.
///
/// # Errors
/// One line for stderr.
pub async fn run(
    conn: &Conn,
    requested: Option<String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<(), CliError> {
    let (daemon_build, old_instance) = probe_daemon(conn).await?;
    let label = host_label().ok_or_else(|| msg::UNSUPPORTED_HOST.to_owned())?;
    if PUBKEY.is_empty() {
        return Err(msg::NO_KEY.to_owned().into());
    }
    // Held until `run` returns: one update at a time per install directory.
    let install_dir = exe_dir()?;
    let _lock = prepare(&install_dir)?;
    let base = env(URL_ENV)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE.to_owned());
    let outcome = apply(
        &Inputs {
            install_dir: &install_dir,
            base: &base,
            pubkey: PUBKEY,
            own_version: crate::build::VERSION,
            label,
            requested: requested.as_deref(),
        },
        &staged_runs,
    )
    .await?;
    let Outcome::Installed(target) = outcome else {
        say(&msg::up_to_date_for(crate::build::VERSION, &daemon_build));
        return Ok(());
    };
    say(&msg::installed(&target));
    if !stop_daemon(conn)
        .await
        .map_err(|cause| msg::stop_failed(&target, &cause))?
    {
        say(&msg::gone_meanwhile(&target));
        return Ok(());
    }
    let deadline = tokio::time::Instant::now() + WAIT;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(POLL).await;
        // The old daemon may still answer while it shuts down.
        match judge(&probe_once(conn).await, &old_instance, &target) {
            Verdict::Wait => {}
            Verdict::Running => {
                say(&msg::running(&target));
                return Ok(());
            }
            Verdict::OtherProtocol { daemon } => {
                say(&msg::other_protocol(&target, daemon));
                return Ok(());
            }
            Verdict::WrongVersion(build) => {
                return Err(msg::wrong_version(&target, &build).into());
            }
        }
    }
    Err(CliError::NotRunning(msg::no_daemon_came_back(&target)))
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
