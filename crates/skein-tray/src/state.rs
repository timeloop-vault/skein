//! The pure reducer behind the tray shell: how a session [`Update`] changes
//! the [`TrayState`], and whether the menu then has to be rebuilt.

use crate::menu::{self, TrayState};
use crate::session::Update;

/// What the shell does after an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing the menu shows changed; do not rebuild it (an open menu would
    /// flicker or close on the 3 s poll).
    Unchanged,
    /// Rebuild the menu and the tooltip.
    Changed,
    /// The connection is gone; the helper exits.
    Close,
}

/// Applies `update` to `state`. A status never clears the notice; only a
/// click ([`clear_notice`]) or a newer notice does.
pub fn apply(state: &mut TrayState, update: Update) -> Effect {
    match update {
        Update::Status(running) => {
            let before = state.clone();
            state.running = Some(running);
            changed(&before, state)
        }
        Update::Accept(accept) => {
            // Only the line is shown: a new retry error must not rebuild.
            let before = menu::accept_line(state.accept.as_ref());
            state.accept = accept;
            if before == menu::accept_line(state.accept.as_ref()) {
                Effect::Unchanged
            } else {
                Effect::Changed
            }
        }
        // Sent by the shell's session thread; the menu does not show it.
        Update::Notify(_) => Effect::Unchanged,
        Update::Notice(text) => set_notice(state, text),
        Update::Closed => Effect::Close,
    }
}

/// Shows `text` as the notice.
pub fn set_notice(state: &mut TrayState, text: String) -> Effect {
    let before = state.clone();
    state.notice = Some(text);
    changed(&before, state)
}

/// The user clicked a menu action: the notice has been seen, drop it.
pub fn clear_notice(state: &mut TrayState) -> Effect {
    let before = state.clone();
    state.notice = None;
    changed(&before, state)
}

fn changed(before: &TrayState, after: &TrayState) -> Effect {
    if before == after {
        Effect::Unchanged
    } else {
        Effect::Changed
    }
}

#[cfg(test)]
mod tests {
    use skein_proto::accept::{AcceptState, AcceptStatus};

    use super::*;

    fn listening(connected_devices: u32) -> AcceptStatus {
        AcceptStatus {
            enabled: true,
            address: Some("10.0.0.2".into()),
            port: 7443,
            workspace_root: None,
            state: AcceptState::Listening,
            listening: Some("10.0.0.2:7443".into()),
            error: None,
            workspace_root_error: None,
            set_by_start_command: false,
            workspace_root_set_by_start_command: false,
            unsupported: None,
            connected_devices,
            app_connected: false,
        }
    }

    fn state() -> TrayState {
        TrayState {
            label: "Skein".into(),
            running: None,
            notice: None,
            accept: None,
        }
    }

    #[test]
    fn the_first_status_changes_and_a_repeat_does_not() {
        let mut s = state();
        assert_eq!(apply(&mut s, Update::Status(vec![])), Effect::Changed);
        assert_eq!(apply(&mut s, Update::Status(vec![])), Effect::Unchanged);
        assert_eq!(s.running, Some(vec![]));
    }

    #[test]
    fn a_status_keeps_the_notice() {
        let mut s = state();
        apply(&mut s, Update::Status(vec![]));
        assert_eq!(apply(&mut s, Update::Notice("x".into())), Effect::Changed);
        assert_eq!(apply(&mut s, Update::Status(vec![])), Effect::Unchanged);
        assert_eq!(s.notice.as_deref(), Some("x"));
    }

    #[test]
    fn a_click_clears_the_notice_and_a_newer_one_replaces_it() {
        let mut s = state();
        assert_eq!(clear_notice(&mut s), Effect::Unchanged);
        set_notice(&mut s, "a".into());
        assert_eq!(set_notice(&mut s, "b".into()), Effect::Changed);
        assert_eq!(s.notice.as_deref(), Some("b"));
        assert_eq!(clear_notice(&mut s), Effect::Changed);
        assert_eq!(s.notice, None);
    }

    #[test]
    fn the_same_notice_twice_changes_once() {
        let mut s = state();
        assert_eq!(set_notice(&mut s, "a".into()), Effect::Changed);
        assert_eq!(set_notice(&mut s, "a".into()), Effect::Unchanged);
    }

    #[test]
    fn an_accept_update_changes_only_when_the_line_does() {
        let mut s = state();
        assert_eq!(apply(&mut s, Update::Accept(None)), Effect::Unchanged);
        let first = Update::Accept(Some(listening(0)));
        assert_eq!(apply(&mut s, first.clone()), Effect::Changed);
        assert_eq!(apply(&mut s, first), Effect::Unchanged);
        let mut unseen = listening(0);
        unseen.workspace_root = Some("/ws".into());
        assert_eq!(
            apply(&mut s, Update::Accept(Some(unseen))),
            Effect::Unchanged
        );
        let second = Update::Accept(Some(listening(1)));
        assert_eq!(apply(&mut s, second), Effect::Changed);
        assert_eq!(apply(&mut s, Update::Accept(None)), Effect::Changed);
        assert_eq!(s.accept, None);
    }

    #[test]
    fn closed_asks_to_exit() {
        assert_eq!(apply(&mut state(), Update::Closed), Effect::Close);
    }
}
