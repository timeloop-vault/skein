//! What the delivery worker needs of a structured harness (#937): one that
//! has no PTY, whose prompt is a single ACP `session/prompt` call instead of
//! a paste and an Enter. Beside [`PtyPort`](super::PtyPort).

use skein_proto::request::PromptImage;

/// A structured harness's session, seen from the delivery worker.
pub trait StructuredPort: Send + Sync {
    /// The harness has a live structured session that can take a prompt.
    fn live(&self, harness_id: &str) -> bool;
    /// Send `text` and `images` as one prompt. `false` when it could not be
    /// sent.
    fn send_prompt(&self, harness_id: &str, text: &str, images: Vec<PromptImage>) -> bool;
}

/// The port until a runner supplies a real one: never live, never sends.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStructured;

impl StructuredPort for NoStructured {
    fn live(&self, _: &str) -> bool {
        false
    }
    fn send_prompt(&self, _: &str, _: &str, _: Vec<PromptImage>) -> bool {
        false
    }
}
