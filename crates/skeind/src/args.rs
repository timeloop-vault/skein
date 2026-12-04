//! Command-line parsing, by hand and pure so it can be unit-tested.
//!
//! Every value is required and none has a default: nothing may start a daemon
//! by accident against a real profile.

use std::path::PathBuf;

/// What `skeind` was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Run(Args),
}

/// The three required settings.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    /// The bundle identifier of the profile; names the endpoint.
    pub identifier: String,
    /// Where `skein.db` and the other daemon state live.
    pub data_dir: PathBuf,
    /// The directory holding the shipped `harness-config/` bundle.
    pub resource_dir: PathBuf,
}

pub const USAGE: &str = "\
Usage: skeind --identifier <bundle identifier> --data-dir <path> --resource-dir <path>
       skeind --help | --version

The Skein daemon: serves the local socket until Ctrl+C.

  --identifier    bundle identifier of the profile (names the socket)
  --data-dir      directory holding skein.db and the other daemon state
  --resource-dir  directory containing the harness-config/ bundle

All three are required and none has a default.

WARNING: there is no lock file yet (#798). Never point --data-dir at a
profile that a running Skein app, or another skeind with a different
identifier, is using: two daemons on one skein.db erase each other's rooms.";

/// Parses the arguments after the program name.
///
/// # Errors
/// A message naming the unknown, repeated, valueless or missing argument.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let mut identifier = None;
    let mut data_dir = None;
    let mut resource_dir = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--version" | "-V" => return Ok(Command::Version),
            "--identifier" => &mut identifier,
            "--data-dir" => &mut data_dir,
            "--resource-dir" => &mut resource_dir,
            other => return Err(format!("unknown argument `{other}`")),
        };
        let value = it
            .next()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("`{arg}` needs a value"))?;
        if slot.replace(value).is_some() {
            return Err(format!("`{arg}` given twice"));
        }
    }
    let need = |v: Option<String>, name: &str| v.ok_or_else(|| format!("missing {name}"));
    Ok(Command::Run(Args {
        identifier: need(identifier, "--identifier")?,
        data_dir: need(data_dir, "--data-dir")?.into(),
        resource_dir: need(resource_dir, "--resource-dir")?.into(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Command, String> {
        parse(a.iter().map(ToString::to_string))
    }

    #[test]
    fn full_set_parses() {
        let c = p(&[
            "--identifier",
            "x.y",
            "--data-dir",
            "d",
            "--resource-dir",
            "r",
        ])
        .unwrap();
        assert_eq!(
            c,
            Command::Run(Args {
                identifier: "x.y".into(),
                data_dir: "d".into(),
                resource_dir: "r".into()
            })
        );
    }

    #[test]
    fn help_and_version_win() {
        assert_eq!(p(&["--help"]).unwrap(), Command::Help);
        assert_eq!(
            p(&["--identifier", "a", "--version"]).unwrap(),
            Command::Version
        );
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(p(&[]).unwrap_err().contains("missing --identifier"));
        assert!(p(&["--identifier", "a", "--data-dir", "d"]).is_err());
        assert!(p(&["--identifier"]).is_err());
        assert!(p(&["--identifier", "a", "--identifier", "b"]).is_err());
        assert!(p(&["--nope"]).is_err());
        assert!(p(&["--identifier", ""]).is_err());
    }
}
