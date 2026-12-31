//! Where the accept setting may not listen.

/// The refusal code on an OS where the setting may not open a listener, or
/// `None` where it may. #1209 removes this.
#[must_use]
pub fn setting_refusal() -> Option<&'static str> {
    cfg!(windows).then_some("windows_not_supported")
}
