//! Reading a deep link of ours, and which schemes are ours (epic #255).

use std::path::PathBuf;

use tauri::Url;

/// What a link of ours asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkAction {
    /// `<scheme>://open` with no path: bring Skein to the front.
    Focus,
    /// `<scheme>://open?path=<absolute path>`.
    Open(PathBuf),
    /// `<scheme>://room/<roomId>[?daemon=<daemonId>][&harness=<harnessId>]`:
    /// jump to a room. No `daemon` means the local daemon (D19).
    Room {
        room_id: String,
        harness_id: Option<String>,
        daemon_id: Option<String>,
    },
}

/// An id a room link may carry: 1-64 of `[A-Za-z0-9_-]`. Skein's own ids
/// are uuids or short slugs; anything wider is refused rather than passed
/// on to the frontend.
pub(super) fn valid_link_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Read a deep link. `None` for a scheme that isn't one of `schemes`,
/// for any verb but `open` and `room`, for a malformed room, harness or daemon
/// id (the whole link, not just the harness part), and for a relative `path` — a link carries
/// no working directory to resolve one against, so guessing would open
/// the wrong folder rather than none.
///
/// The value is form-decoded (`query_pairs`), so a literal `+` in a
/// hand-typed link reads as a space; the `skein` command percent-encodes
/// every byte and never produces one.
pub(crate) fn link_action(url: &Url, schemes: &[String]) -> Option<LinkAction> {
    if !schemes.iter().any(|s| s == url.scheme()) {
        return None;
    }
    // `skein://open?…` parses with host `open`; tolerate `skein:open?…`
    // and `skein:///open?…` as well, which some launchers produce. Then
    // the verb is the first path segment and `rest` what follows it.
    let (verb, rest) = if let Some(host) = url.host_str().filter(|h| !h.is_empty()) {
        (host, url.path())
    } else {
        let path = url.path().trim_start_matches('/');
        path.split_once('/').unwrap_or((path, ""))
    };
    match verb {
        "open" if url.host_str().is_some_and(|h| !h.is_empty()) || rest.is_empty() => {
            open_action(url)
        }
        "room" => room_action(url, rest),
        _ => None,
    }
}

/// `<scheme>://room/<roomId>[?daemon=<daemonId>][&harness=<harnessId>]`, `rest` being what
/// follows the verb. One path segment, a trailing slash tolerated.
pub(super) fn room_action(url: &Url, rest: &str) -> Option<LinkAction> {
    let room_id = rest.trim_matches('/');
    if !valid_link_id(room_id) {
        return None;
    }
    let harness_id = optional_id(url, "harness").ok()?;
    let daemon_id = optional_id(url, "daemon").ok()?;
    Some(LinkAction::Room {
        room_id: room_id.to_owned(),
        harness_id,
        daemon_id,
    })
}

/// A malformed id in a link's query; the whole link is refused.
struct InvalidId;

/// A query id: `Ok(None)` for an absent or empty parameter.
fn optional_id(url: &Url, key: &str) -> Result<Option<String>, InvalidId> {
    match url.query_pairs().find(|(k, _)| k == key) {
        Some((_, v)) if !v.is_empty() => {
            if valid_link_id(&v) {
                Ok(Some(v.into_owned()))
            } else {
                Err(InvalidId)
            }
        }
        _ => Ok(None),
    }
}

/// `<scheme>://open[?path=<absolute path>]`.
pub(super) fn open_action(url: &Url) -> Option<LinkAction> {
    let Some(raw) = url
        .query_pairs()
        .find_map(|(k, v)| (k == "path").then(|| v.into_owned()))
        .filter(|v| !v.is_empty())
    else {
        return Some(LinkAction::Focus);
    };
    let path = PathBuf::from(raw);
    path.is_absolute().then_some(LinkAction::Open(path))
}

/// The URL schemes this build answers to, from the deep-link plugin's
/// config. Per build profile (`skein`, `skein-local`, `skein-dev`) so a
/// dev build never steals a link meant for the daily driver — the same
/// trap as the AUMID on #155.
pub(crate) fn configured_schemes(config: &tauri::Config) -> Vec<String> {
    config
        .plugins
        .0
        .get("deep-link")
        .and_then(|v| v.get("desktop"))
        .and_then(|v| v.get("schemes"))
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
