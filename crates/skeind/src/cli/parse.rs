//! Parsing of the host subcommands `pair`, `devices`, `peers`, `accept` and `update`,
//! pure like `args.rs` (a relative `--workspace-root` reads the current directory). Flags may come in any order after the subcommand; a repeated
//! flag, an unknown flag or a stray positional is an error.

use std::path::{self, PathBuf};

use super::{AcceptAction, Action, Conn, Invocation};
use crate::args::Command;

/// The environment variable `--identifier` falls back to.
pub const IDENTIFIER_ENV: &str = "SKEIND_IDENTIFIER";
/// The environment variable `--data-dir` falls back to.
pub const DATA_DIR_ENV: &str = "SKEIND_DATA_DIR";

/// Whether `arg` names a host subcommand.
pub fn is_subcommand(arg: &str) -> bool {
    matches!(arg, "pair" | "devices" | "peers" | "accept" | "update")
}

/// `30d`, `12h`, `5m` or `90s` as seconds: a positive integer and one unit.
///
/// # Errors
/// A message when the text is not that shape, is zero or overflows.
pub fn parse_expiry(text: &str) -> Result<u64, String> {
    let bad =
        || format!("`--expires` needs a positive number and a unit s, m, h or d, not `{text}`");
    let unit = text.chars().next_back().ok_or_else(bad)?;
    let secs_per: u64 = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return Err(bad()),
    };
    let digits = &text[..text.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let n: u64 = digits.parse().map_err(|_| bad())?;
    if n == 0 {
        return Err(bad());
    }
    n.checked_mul(secs_per)
        .ok_or_else(|| format!("`--expires` is too large: `{text}`"))
}

/// Parses the arguments after the subcommand `sub` (`pair`, `devices`, `peers`, `accept` or
/// `update`).
///
/// # Errors
/// A message naming the unknown, repeated, valueless or missing argument.
pub fn parse<I: IntoIterator<Item = String>>(
    sub: &str,
    args: I,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Command, String> {
    let pair = sub == "pair";
    let update = sub == "update";
    let accept = sub == "accept";
    let mut identifier = None;
    let mut data_dir = None;
    let mut name = None;
    let mut expires = None;
    let mut version = None;
    let mut on = OnFlags::default();
    let mut positionals = Vec::new();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "--identifier" => &mut identifier,
            "--data-dir" => &mut data_dir,
            "--name" if pair => &mut name,
            "--expires" if pair => &mut expires,
            "--version" if update => &mut version,
            "--address" if accept => &mut on.address,
            "--port" if accept => &mut on.port,
            "--workspace-root" if accept => &mut on.workspace_root,
            "--no-workspace-root" if accept => {
                if std::mem::replace(&mut on.no_workspace_root, true) {
                    return Err(format!("`{arg}` given twice"));
                }
                continue;
            }
            other if other.starts_with('-') => return Err(format!("unknown argument `{other}`")),
            _ => {
                positionals.push(arg);
                continue;
            }
        };
        let value = it
            .next()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("`{arg}` needs a value"))?;
        if slot.replace(value).is_some() {
            return Err(format!("`{arg}` given twice"));
        }
    }
    let action = if update {
        if let Some(extra) = positionals.first() {
            return Err(format!("unexpected argument `{extra}`"));
        }
        Action::Update { version }
    } else if pair {
        if let Some(extra) = positionals.first() {
            return Err(format!("unexpected argument `{extra}`"));
        }
        let expires_in_secs = expires.as_deref().map(parse_expiry).transpose()?;
        Action::Pair {
            name,
            expires_in_secs,
        }
    } else if sub == "peers" {
        peers_action(positionals)?
    } else if accept {
        Action::Accept(accept_action(positionals, on)?)
    } else {
        let mut rest = positionals.into_iter();
        match (rest.next().as_deref(), rest.next(), rest.next()) {
            (None, ..) => Action::List,
            (Some("revoke"), Some(device_id), None) => Action::Revoke { device_id },
            (Some("revoke"), None, _) => return Err("`revoke` needs a device id".to_owned()),
            (Some("revoke"), Some(_), Some(extra)) => {
                return Err(format!("unexpected argument `{extra}`"));
            }
            (Some(other), ..) => return Err(format!("unknown argument `{other}`")),
        }
    };
    let setting = |v: Option<String>, flag: &str, var: &str| {
        v.or_else(|| env(var).filter(|v| !v.is_empty()))
            .ok_or_else(|| format!("missing {flag} (or set {var})"))
    };
    Ok(Command::Cli(Invocation {
        conn: Conn {
            identifier: setting(identifier, "--identifier", IDENTIFIER_ENV)?,
            data_dir: PathBuf::from(setting(data_dir, "--data-dir", DATA_DIR_ENV)?),
        },
        action,
    }))
}

/// The flags only `accept on` takes, as they were given.
#[derive(Default)]
struct OnFlags {
    address: Option<String>,
    port: Option<String>,
    workspace_root: Option<String>,
    no_workspace_root: bool,
}

impl OnFlags {
    /// The name of one that was given.
    fn first(&self) -> Option<&'static str> {
        [
            (self.address.is_some(), "--address"),
            (self.port.is_some(), "--port"),
            (self.workspace_root.is_some(), "--workspace-root"),
            (self.no_workspace_root, "--no-workspace-root"),
        ]
        .into_iter()
        .find_map(|(given, flag)| given.then_some(flag))
    }
}

/// The action of `accept` from its positionals and flags.
fn accept_action(positionals: Vec<String>, flags: OnFlags) -> Result<AcceptAction, String> {
    let mut rest = positionals.into_iter();
    let verb = rest.next();
    if let Some(extra) = rest.next() {
        return Err(format!("unexpected argument `{extra}`"));
    }
    let action = match verb.as_deref() {
        Some("on") => return accept_on(flags),
        None | Some("status") => AcceptAction::Status,
        Some("off") => AcceptAction::Off,
        Some(other) => return Err(format!("unknown argument `{other}`")),
    };
    match flags.first() {
        Some(flag) => Err(format!("`{flag}` is only for `accept on`")),
        None => Ok(action),
    }
}

fn accept_on(flags: OnFlags) -> Result<AcceptAction, String> {
    let port = flags
        .port
        .map(|v| {
            v.parse::<u16>()
                .map_err(|_| format!("`--port` needs a port number, not `{v}`"))
        })
        .transpose()?;
    let workspace_root = match (flags.workspace_root, flags.no_workspace_root) {
        (Some(_), true) => {
            return Err("`--workspace-root` and `--no-workspace-root` exclude each other".into());
        }
        (Some(v), false) => Some(absolute(&v)?),
        // Empty clears the stored root.
        (None, true) => Some(String::new()),
        (None, false) => None,
    };
    Ok(AcceptAction::On {
        address: flags.address,
        port,
        workspace_root,
    })
}

/// `root` made absolute against the current directory: the daemon's own is
/// another one.
fn absolute(root: &str) -> Result<String, String> {
    path::absolute(root)
        .map_err(|e| format!("cannot make `{root}` an absolute path: {e}"))?
        .into_os_string()
        .into_string()
        .map_err(|_| format!("the absolute path of `{root}` is not valid UTF-8"))
}

/// The action of `peers` from its positionals.
fn peers_action(positionals: Vec<String>) -> Result<Action, String> {
    let mut rest = positionals.into_iter();
    let action = match rest.next().as_deref() {
        None => Action::Peers,
        Some("rooms") => {
            let daemon_id = rest.next().ok_or("`rooms` needs a daemon id")?;
            let allowed = match rest.next().as_deref() {
                Some("on") => true,
                Some("off") => false,
                Some(other) => return Err(format!("`rooms` needs `on` or `off`, not `{other}`")),
                None => return Err("`rooms` needs `on` or `off`".to_owned()),
            };
            Action::PeersRooms { daemon_id, allowed }
        }
        Some("revoke") => Action::PeersRevoke {
            daemon_id: rest.next().ok_or("`revoke` needs a daemon id")?,
        },
        Some(other) => return Err(format!("unknown argument `{other}`")),
    };
    match rest.next() {
        Some(extra) => Err(format!("unexpected argument `{extra}`")),
        None => Ok(action),
    }
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
