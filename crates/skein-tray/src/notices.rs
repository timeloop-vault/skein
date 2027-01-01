//! Which OS notifications the helper owes (#1210): accepting connections was
//! turned on, and a device paired. Pure; `shell/notify.rs` sends them.
//!
//! The app sends the same two while it is connected, so the helper stays
//! silent only if the app was connected at both ends of the change: a rare
//! duplicate is better than a miss. The texts are those of
//! `app/src/thisComputer/acceptNotices.ts`.

use std::collections::HashSet;

use skein_proto::accept::{AcceptState, AcceptStatus};
use skein_proto::devices::DeviceList;

/// Characters of a device name a notification shows at most.
pub const DEVICE_NAME_MAX: usize = 60;

/// One notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// What the helper has seen so far.
#[derive(Debug, Default)]
pub struct Watch {
    /// The last status read: its state and whether an app was connected.
    last: Option<(AcceptState, bool)>,
    /// Every device id of any list read; `None` until the first one. It only
    /// grows, so it stays right across periods with accepting off.
    known: Option<HashSet<String>>,
    /// An app was connected at every status since the last list read.
    app_since_list: bool,
}

impl Watch {
    /// Whether the device list has to be read for this status: always while
    /// accepting, and while off until the baseline exists.
    #[must_use]
    pub fn wants_devices(&self, status: &AcceptStatus) -> bool {
        status.state != AcceptState::Off || self.known.is_none()
    }

    /// Takes one successful read of the status, with the device list if it was
    /// read too, and returns what to notify. The first status and the first
    /// list are baselines.
    pub fn observe(&mut self, status: &AcceptStatus, devices: Option<&DeviceList>) -> Vec<Notice> {
        let mut notices = Vec::new();
        let app = status.app_connected;
        if let Some((state, app_before)) = self.last.replace((status.state, app))
            && state == AcceptState::Off
            && status.state != AcceptState::Off
            && !(app_before && app)
        {
            notices.push(turned_on(status));
        }
        self.app_since_list &= app;
        if let Some(list) = devices {
            let first = self.known.is_none();
            let known = self.known.get_or_insert_default();
            for device in &list.devices {
                let new = known.insert(device.id.clone());
                if new && !first && device.revoked_ms.is_none() && !self.app_since_list {
                    notices.push(paired(&device.name));
                }
            }
            self.app_since_list = app;
        }
        notices
    }
}

/// Where other computers connect, an IPv6 address in brackets.
fn endpoint(status: &AcceptStatus) -> String {
    let port = status.port;
    match &status.address {
        Some(host) if host.contains(':') => format!("[{host}]:{port}"),
        Some(host) => format!("{host}:{port}"),
        None => status
            .listening
            .clone()
            .unwrap_or_else(|| format!("port {port}")),
    }
}

fn turned_on(status: &AcceptStatus) -> Notice {
    Notice {
        title: "Skein accepts connections".to_owned(),
        body: format!(
            "Other computers can connect to this one on {}.",
            endpoint(status)
        ),
    }
}

/// Whether `c` is a control, format, line or paragraph separator character
/// (Unicode `Cc`, `Cf`, `Zl`, `Zp`), or a noncharacter, which the XML of a
/// Windows toast may not hold.
fn is_unprintable(c: char) -> bool {
    c.is_control()
        || u32::from(c) & 0xfffe == 0xfffe
        || matches!(c,
            '\u{fdd0}'..='\u{fdef}' |
            '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}'
            | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}'
            | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
}

/// The name comes from the other device: no control or format characters
/// (newlines, direction overrides) and a bounded length.
fn device_name(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| !is_unprintable(*c)).collect();
    let cut: String = clean.trim().chars().take(DEVICE_NAME_MAX).collect();
    match cut.trim() {
        "" => "An unnamed device".to_owned(),
        name => name.to_owned(),
    }
}

fn paired(name: &str) -> Notice {
    Notice {
        title: "New device paired".to_owned(),
        body: format!(
            "{} can now log in to this computer as you.",
            device_name(name)
        ),
    }
}

#[cfg(test)]
mod tests;
