//! What a viewer's attach found and how a child's exit is recorded.

/// What `attach` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachOutcome {
    /// The child is still running; events will flow to the new sink.
    Live,
    /// The child had already exited; the new sink was sent `Exit` once.
    Exited { code: Option<u32> },
}

/// A recorded child exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitRecord {
    pub code: Option<u32>,
}
