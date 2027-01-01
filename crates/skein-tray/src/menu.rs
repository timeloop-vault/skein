//! The pure menu model: what the tray menu shows for a given state.
//!
//! The OS shell turns [`Entry`] values into native menu items and reports a
//! click by the string id of its [`Action`].

use std::net::Ipv6Addr;

use skein_proto::RunningHarness;
use skein_proto::accept::{AcceptState, AcceptStatus};

/// Everything the menu depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    /// The display name of the profile ("Skein (local)").
    pub label: String,
    /// The harnesses the daemon reports running; `None` until a status is read.
    pub running: Option<Vec<RunningHarness>>,
    /// A one-line problem to show, such as a refused stop.
    pub notice: Option<String>,
    /// Whether this computer accepts connections; `None` when not known.
    pub accept: Option<AcceptStatus>,
}

/// What a click on an item asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    OpenSkein,
    StopDaemon,
}

impl Action {
    /// The stable id the OS menu reports a click by.
    #[must_use]
    pub const fn as_id(self) -> &'static str {
        match self {
            Self::OpenSkein => "open-skein",
            Self::StopDaemon => "stop-daemon",
        }
    }

    /// The action for a reported id, `None` for an unknown one.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [Self::OpenSkein, Self::StopDaemon]
            .into_iter()
            .find(|a| a.as_id() == id)
    }
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Greyed, not clickable.
    Label(String),
    Separator,
    Item {
        action: Action,
        text: String,
    },
    Submenu {
        text: String,
        entries: Vec<Entry>,
    },
}

fn count_line(running: Option<&[RunningHarness]>) -> String {
    match running.map(<[_]>::len) {
        None => "Connecting…".into(),
        Some(0) => "No harnesses running".into(),
        Some(1) => "1 harness running".into(),
        Some(n) => format!("{n} harnesses running"),
    }
}

/// The line about network connections; `None` when off or not known.
pub(crate) fn accept_line(accept: Option<&AcceptStatus>) -> Option<String> {
    let accept = accept?;
    match accept.state {
        AcceptState::Off => None,
        AcceptState::Listening => {
            let on = accept.listening.as_deref()?;
            let devices = match accept.connected_devices {
                0 => "no devices connected".into(),
                1 => "1 device connected".into(),
                n => format!("{n} devices connected"),
            };
            Some(format!("Accepting connections on {on}, {devices}"))
        }
        AcceptState::Retrying => {
            let address = accept.address.as_deref()?;
            let port = accept.port;
            let on = if address.parse::<Ipv6Addr>().is_ok() {
                format!("[{address}]:{port}")
            } else {
                format!("{address}:{port}")
            };
            Some(format!("Waiting to accept connections on {on}"))
        }
    }
}

fn harness_line(h: &RunningHarness) -> String {
    match (h.room_name.is_empty(), h.harness_name.is_empty()) {
        (true, true) => h.harness_id.clone(),
        (false, true) => h.room_name.clone(),
        (true, false) => h.harness_name.clone(),
        (false, false) => format!("{} · {}", h.room_name, h.harness_name),
    }
}

fn stop_text(running: Option<&[RunningHarness]>) -> String {
    match running.map(<[_]>::len) {
        None | Some(0) => "Stop daemon".into(),
        Some(1) => "Stop daemon and 1 harness".into(),
        Some(n) => format!("Stop daemon and {n} harnesses"),
    }
}

/// The menu for `state`.
#[must_use]
pub fn build(state: &TrayState) -> Vec<Entry> {
    let running = state.running.as_deref();
    let mut menu = vec![
        Entry::Label(state.label.clone()),
        Entry::Separator,
        Entry::Label(count_line(running)),
    ];
    if let Some(line) = accept_line(state.accept.as_ref()) {
        menu.push(Entry::Label(line));
    }
    if let Some(notice) = &state.notice {
        menu.push(Entry::Label(notice.clone()));
    }
    menu.push(Entry::Item {
        action: Action::OpenSkein,
        text: "Open Skein".into(),
    });
    menu.push(Entry::Separator);

    let harnesses = running.unwrap_or_default();
    let mut sub: Vec<Entry> = harnesses
        .iter()
        .map(|h| Entry::Label(harness_line(h)))
        .collect();
    if !harnesses.is_empty() {
        sub.push(Entry::Separator);
    }
    sub.push(Entry::Item {
        action: Action::StopDaemon,
        text: stop_text(running),
    });
    menu.push(Entry::Submenu {
        text: "Stop Skein daemon".into(),
        entries: sub,
    });
    menu
}

/// The icon's hover text: `"<label>: <count line>"`, and the connections line
/// on a second one. Windows cuts it at 127 characters, so the count is first.
#[must_use]
pub fn tooltip(state: &TrayState) -> String {
    let mut text = format!("{}: {}", state.label, count_line(state.running.as_deref()));
    if let Some(line) = accept_line(state.accept.as_ref()) {
        text.push('\n');
        text.push_str(&line);
    }
    text
}

#[cfg(test)]
mod tests;
