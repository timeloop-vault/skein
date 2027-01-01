//! Command-line parsing, by hand and pure so it can be unit-tested.
//!
//! Every value is required and none has a default: nothing may start a daemon
//! by accident against a real profile.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

/// What `skeind` was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Run(Args),
    /// A host command (`pair`, `devices`, `peers`, `accept`, `update`): talks to a running daemon.
    Cli(crate::cli::Invocation),
}

/// The four required settings.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    /// The bundle identifier of the profile; names the endpoint.
    pub identifier: String,
    /// Where `skein.db` and the other daemon state live.
    pub data_dir: PathBuf,
    /// The directory holding the shipped `harness-config/` bundle.
    pub resource_dir: PathBuf,
    /// Where the daily-rotating `skeind.log.*` goes.
    pub log_dir: PathBuf,
    /// The optional workspace root (#981): `--workspace-root`, else
    /// `SKEIND_WORKSPACE_ROOT`; none when both are absent or empty.
    pub workspace_root: Option<PathBuf>,
    /// The deep-link scheme of room and harness links (#1093):
    /// `--link-scheme`, else `SKEIND_LINK_SCHEME`; none when both are absent
    /// or empty, and then the agent API hands out no links.
    pub link_scheme: Option<String>,
    /// The network listener's address (#978): `--listen` only, no
    /// environment variable and no default; none = no listener.
    pub listen: Option<SocketAddr>,
}

/// The environment variable `--workspace-root` falls back to.
pub const WORKSPACE_ROOT_ENV: &str = "SKEIND_WORKSPACE_ROOT";
/// The environment variable `--link-scheme` falls back to.
pub const LINK_SCHEME_ENV: &str = "SKEIND_LINK_SCHEME";

pub const USAGE: &str =
    "Usage: skeind --identifier <bundle identifier> --data-dir <path> --resource-dir <path>
              --log-dir <path> [--workspace-root <path>] [--listen <addr:port>]
              [--link-scheme <scheme>]
       skeind pair [--name <device>] [--expires <duration>] [HOST OPTIONS]
       skeind devices [HOST OPTIONS]
       skeind devices revoke <device-id> [HOST OPTIONS]
       skeind peers [HOST OPTIONS]
       skeind peers rooms <daemon-id> on|off [HOST OPTIONS]
       skeind peers revoke <daemon-id> [HOST OPTIONS]
       skeind accept [status] [HOST OPTIONS]
       skeind accept on [--address <ip>] [--port <n>]
              [--workspace-root <path> | --no-workspace-root] [HOST OPTIONS]
       skeind accept off [HOST OPTIONS]
       skeind update [--version <version>] [HOST OPTIONS]
       skeind --help | --version

The Skein daemon: serves the local socket until it is asked to stop (a
stop request, SIGTERM/SIGINT/SIGHUP, or Ctrl+C / console close on Windows),
then stops its harnesses, flushes the rooms and exits 0.

  --identifier    bundle identifier of the profile (names the socket)
  --data-dir      directory holding skein.db and the other daemon state
  --resource-dir  directory containing the harness-config/ bundle
  --log-dir       directory for the daily-rotating skeind.log.YYYY-MM-DD

All four are required and none has a default.

  --workspace-root  optional folder holding the checkouts clients may list and
                    browse; falls back to SKEIND_WORKSPACE_ROOT. It must exist.

  --link-scheme     optional deep-link scheme (e.g. skein) of the room and
                    harness links agents get; falls back to SKEIND_LINK_SCHEME.
                    Without it there are no links.

  --listen          optional address for other devices to connect to, e.g.
                    100.64.0.5:7443 or [::1]:7443. Off by default, no default
                    address; TLS, and a device must be paired first. An
                    unspecified address (0.0.0.0, [::]) listens on every
                    interface and is logged as a warning.

The daemon holds an exclusive lock on <data-dir>/skeind.lock and refuses to
start when a running Skein app or another skeind owns the data dir.

Host commands talk to the running daemon over its local socket and start
nothing; they take no instance lock (update locks its install directory):

  pair      open a pairing and print the pairing string alone on stdout (the
            note goes to stderr). Valid for 5 minutes, works once. A new
            pairing voids the previous one.
              --name <device>      name for the device (the daemon validates it)
              --expires <duration> lifetime of the device token: a positive
                                   number and s, m, h or d (30d, 12h); default
                                   no expiry
  devices   list the paired devices
  devices revoke <device-id>   revoke one
  peers     list the linked daemons, their link state and rooms switch
  peers rooms <daemon-id> on|off   set a peer's rooms switch
  peers revoke <daemon-id>     revoke a peer's credential
  accept    whether this daemon accepts connections from other devices; the
            setting is saved and off by default
              status   where it stands (the default)
              on       --address <ip>       address to listen on; needed
                                            the first time
                       --port <n>           default 7443
                       --workspace-root <path>  folder remote devices may
                                            create rooms from
                       --no-workspace-root  clear it
              off      close the listener and its connections; pairings
                       are kept
  update    replace this host's skeind with the newest signed host package
            (or --version <version>), then stop the daemon so the service
            manager restarts it: running harnesses stop and conversations
            resume. Needs a host package install (docs/skeind-host.md).
            Exits 3 when installed but no daemon came back within 60 s.
              SKEIND_UPDATE_URL    release base URL (https; http on loopback)

HOST OPTIONS (must match the running daemon):
  --identifier <id>   falls back to SKEIND_IDENTIFIER
  --data-dir <path>   falls back to SKEIND_DATA_DIR";

/// Parses the arguments after the program name.
///
/// # Errors
/// A message naming the unknown, repeated, valueless or missing argument.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    parse_with_env(args, |name| std::env::var(name).ok())
}

/// [`parse`] with the environment injected, so tests do not touch the
/// process's own.
///
/// # Errors
/// As [`parse`].
pub fn parse_with_env<I: IntoIterator<Item = String>>(
    args: I,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Command, String> {
    let mut args = args.into_iter().peekable();
    if let Some(sub) = args.next_if(|a| crate::cli::is_subcommand(a)) {
        return crate::cli::parse(&sub, args, env);
    }
    let mut identifier = None;
    let mut data_dir = None;
    let mut resource_dir = None;
    let mut log_dir = None;
    let mut workspace_root = None;
    let mut link_scheme = None;
    let mut listen = None;
    let mut it = args;
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--version" | "-V" => return Ok(Command::Version),
            "--identifier" => &mut identifier,
            "--data-dir" => &mut data_dir,
            "--resource-dir" => &mut resource_dir,
            "--log-dir" => &mut log_dir,
            "--workspace-root" => &mut workspace_root,
            "--link-scheme" => &mut link_scheme,
            "--listen" => &mut listen,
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
    let listen = listen
        .map(|v| {
            SocketAddr::from_str(&v).map_err(|e| {
                format!("`--listen` needs <addr:port> such as 100.64.0.5:7443 or [::1]:7443, got `{v}`: {e}")
            })
        })
        .transpose()?;
    let link_scheme = link_scheme
        .map(|v| ("`--link-scheme`", v))
        .or_else(|| {
            env(LINK_SCHEME_ENV)
                .filter(|v| !v.is_empty())
                .map(|v| (LINK_SCHEME_ENV, v))
        })
        .map(|(source, v)| {
            if is_scheme(&v) {
                Ok(v)
            } else {
                Err(format!(
                    "{source} needs a URL scheme such as skein, got `{v}`"
                ))
            }
        })
        .transpose()?;
    Ok(Command::Run(Args {
        identifier: need(identifier, "--identifier")?,
        data_dir: need(data_dir, "--data-dir")?.into(),
        resource_dir: need(resource_dir, "--resource-dir")?.into(),
        log_dir: need(log_dir, "--log-dir")?.into(),
        workspace_root: workspace_root
            .or_else(|| env(WORKSPACE_ROOT_ENV).filter(|v| !v.is_empty()))
            .map(PathBuf::from),
        link_scheme,
        listen,
    }))
}

/// Whether `s` is a URL scheme: an ASCII letter, then letters, digits,
/// `+`, `-` or `.`. The same rule as `skein-tray`'s `--scheme`.
fn is_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Command, String> {
        parse_with_env(a.iter().map(ToString::to_string), |_| None)
    }

    const REQUIRED: [&str; 8] = [
        "--identifier",
        "x.y",
        "--data-dir",
        "d",
        "--resource-dir",
        "r",
        "--log-dir",
        "l",
    ];

    fn root_of(extra: &[&str], env: Option<&str>) -> Option<PathBuf> {
        let a: Vec<String> = REQUIRED
            .iter()
            .chain(extra)
            .map(ToString::to_string)
            .collect();
        let env = env.map(str::to_owned);
        let env = |name: &str| env.clone().filter(|_| name == WORKSPACE_ROOT_ENV);
        match parse_with_env(a, env).unwrap() {
            Command::Run(a) => a.workspace_root,
            _ => panic!("not a run"),
        }
    }

    #[test]
    fn workspace_root_flag_beats_env_and_empty_env_is_unset() {
        assert_eq!(root_of(&[], None), None);
        assert_eq!(root_of(&[], Some("")), None);
        assert_eq!(root_of(&[], Some("/env")), Some("/env".into()));
        assert_eq!(
            root_of(&["--workspace-root", "/flag"], Some("/env")),
            Some("/flag".into())
        );
        assert!(p(&["--workspace-root"]).is_err());
    }

    fn scheme_of(extra: &[&str], env: Option<&str>) -> Result<Option<String>, String> {
        let a: Vec<String> = REQUIRED
            .iter()
            .chain(extra)
            .map(ToString::to_string)
            .collect();
        let env = env.map(str::to_owned);
        let env = |name: &str| env.clone().filter(|_| name == LINK_SCHEME_ENV);
        match parse_with_env(a, env)? {
            Command::Run(a) => Ok(a.link_scheme),
            _ => panic!("not a run"),
        }
    }

    #[test]
    fn link_scheme_flag_beats_env_and_empty_env_is_unset() {
        assert_eq!(scheme_of(&[], None).unwrap(), None);
        assert_eq!(scheme_of(&[], Some("")).unwrap(), None);
        assert_eq!(
            scheme_of(&["--link-scheme", "skein-dev"], None).unwrap(),
            Some("skein-dev".into())
        );
        assert_eq!(scheme_of(&[], Some("skein")).unwrap(), Some("skein".into()));
        assert_eq!(
            scheme_of(&["--link-scheme", "flag"], Some("env")).unwrap(),
            Some("flag".into())
        );
        // The flag wins before the environment's value is looked at.
        assert_eq!(
            scheme_of(&["--link-scheme", "flag"], Some("not a scheme")).unwrap(),
            Some("flag".into())
        );
    }

    #[test]
    fn link_scheme_errors_name_their_source() {
        for bad in ["1skein", "skein://", "sk ein", "-x", "sk_ein"] {
            let e = scheme_of(&["--link-scheme", bad], None).unwrap_err();
            assert!(e.contains("`--link-scheme`"), "{bad}: {e}");
            let e = scheme_of(&[], Some(bad)).unwrap_err();
            assert!(e.contains(LINK_SCHEME_ENV), "{bad}: {e}");
            assert!(!e.contains("--link-scheme"), "{bad}: {e}");
        }
        assert!(scheme_of(&["--link-scheme"], None).is_err());
        assert!(scheme_of(&["--link-scheme", ""], Some("skein")).is_err());
        assert!(
            scheme_of(&["--link-scheme", "a", "--link-scheme", "b"], None)
                .unwrap_err()
                .contains("given twice")
        );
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
            "--log-dir",
            "l",
        ])
        .unwrap();
        assert_eq!(
            c,
            Command::Run(Args {
                identifier: "x.y".into(),
                data_dir: "d".into(),
                resource_dir: "r".into(),
                log_dir: "l".into(),
                workspace_root: None,
                link_scheme: None,
                listen: None,
            })
        );
    }

    fn listen_of(extra: &[&str]) -> Result<Option<SocketAddr>, String> {
        let a: Vec<String> = REQUIRED
            .iter()
            .chain(extra)
            .map(ToString::to_string)
            .collect();
        match parse_with_env(a, |_| None)? {
            Command::Run(a) => Ok(a.listen),
            _ => panic!("not a run"),
        }
    }

    #[test]
    fn listen_parses_v4_and_v6_and_is_off_when_absent() {
        assert_eq!(listen_of(&[]).unwrap(), None);
        assert_eq!(
            listen_of(&["--listen", "127.0.0.1:7443"]).unwrap(),
            Some("127.0.0.1:7443".parse().unwrap())
        );
        assert_eq!(
            listen_of(&["--listen", "[::1]:7443"]).unwrap(),
            Some("[::1]:7443".parse().unwrap())
        );
    }

    #[test]
    fn listen_rejects_anything_but_addr_and_port() {
        for bad in ["7443", "127.0.0.1", "localhost:7443", "[::1]", "x:y", ""] {
            let e = listen_of(&["--listen", bad]).unwrap_err();
            assert!(e.contains("--listen"), "{bad}: {e}");
        }
        assert!(
            listen_of(&["--listen", "nope"])
                .unwrap_err()
                .contains("<addr:port>")
        );
        assert!(listen_of(&["--listen"]).is_err());
        assert!(
            listen_of(&["--listen", "127.0.0.1:1", "--listen", "127.0.0.1:2"])
                .unwrap_err()
                .contains("given twice")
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
    fn host_variables_do_not_touch_run_mode() {
        let env = |name: &str| match name {
            "SKEIND_IDENTIFIER" => Some("env.id".to_owned()),
            "SKEIND_DATA_DIR" => Some("envdir".to_owned()),
            _ => None,
        };
        let none: [String; 0] = [];
        assert!(
            parse_with_env(none, env)
                .unwrap_err()
                .contains("--identifier")
        );
        let a = REQUIRED.iter().map(ToString::to_string);
        match parse_with_env(a, env).unwrap() {
            Command::Run(a) => {
                assert_eq!(a.identifier, "x.y");
                assert_eq!(a.data_dir, PathBuf::from("d"));
            }
            other => panic!("{other:?}"),
        }
        // Run mode without a data dir stays an error whatever the env says.
        let a = ["--identifier", "x.y"].map(ToString::to_string);
        assert!(parse_with_env(a, env).is_err());
    }

    #[test]
    fn first_argument_pair_or_devices_routes_to_the_cli() {
        for sub in ["pair", "devices", "peers", "accept"] {
            let c = parse_with_env(
                [sub, "--identifier", "x.y", "--data-dir", "d"].map(ToString::to_string),
                |_| None,
            )
            .unwrap();
            assert!(matches!(c, Command::Cli(_)), "{sub}: {c:?}");
        }
        // Only as the first argument; later it is an unknown run-mode argument.
        assert!(p(&["--identifier", "x.y", "pair"]).is_err());
        assert!(matches!(p(&["pair", "--help"]).unwrap(), Command::Help));
        assert!(p(&["pair"]).unwrap_err().contains("--identifier"));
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
