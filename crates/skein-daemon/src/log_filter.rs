//! What no log may hold, whatever `RUST_LOG` says (#1109). `skeind`
//! (`skeind/src/logging.rs`) and the app (`setup/logging.rs`) both put this
//! filter on their subscriber.

use tracing::{Level, Metadata};

/// TRACE records from these targets hold secrets. Both come from tungstenite,
/// which logs through `log`: `handshake::client` prints the whole upgrade
/// request, `authorization: Bearer <token>` included (a device or peer token),
/// and `protocol` prints message payloads, which carry a peer token
/// (`peers.mint`'s reply, `peers.link`).
const SECRET_TRACE_TARGETS: [&str; 2] = ["tungstenite::handshake::client", "tungstenite::protocol"];

/// False for the records that hold secrets.
pub fn may_log(meta: &Metadata<'_>) -> bool {
    *meta.level() != Level::TRACE
        || !SECRET_TRACE_TARGETS
            .iter()
            .any(|t| meta.target().starts_with(t))
}
