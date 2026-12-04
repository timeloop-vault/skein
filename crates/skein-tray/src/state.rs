//! The pure reducer behind the tray shell: how a session [`Update`] changes
//! the [`TrayState`], and whether the menu then has to be rebuilt.

use crate::menu::TrayState;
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
    use super::*;

    fn state() -> TrayState {
        TrayState {
            label: "Skein".into(),
            running: None,
            notice: None,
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
    fn closed_asks_to_exit() {
        assert_eq!(apply(&mut state(), Update::Closed), Effect::Close);
    }
}
