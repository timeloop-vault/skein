//! The seam to the two daemons of a link (#1110): this computer's own (A) and
//! a paired host (B). Errors are the daemons' own strings (`unknown_daemon`,
//! `local_only`, ...). Every call must end in bounded time, because the host
//! service holds its gate meanwhile.

use std::future::Future;

use skein_proto::peers::PeerMinted;
use skein_proto::request::PeerLink;

pub(crate) trait Peers: Send + Sync {
    /// Asks the host for a peer credential for the daemon `own_id`.
    fn mint(
        &self,
        host_id: &str,
        own_id: &str,
        name: &str,
    ) -> impl Future<Output = Result<PeerMinted, String>> + Send;
    /// Asks the host to revoke that one credential of `own_id`.
    fn revoke(
        &self,
        host_id: &str,
        own_id: &str,
        credential_id: &str,
    ) -> impl Future<Output = Result<(), String>> + Send;
    /// Gives the local daemon a link to dial.
    fn link(&self, link: PeerLink) -> impl Future<Output = Result<(), String>> + Send;
    /// Deletes the local daemon's link to the host.
    fn unlink(&self, host_id: &str) -> impl Future<Output = Result<(), String>> + Send;
    /// Pauses or resumes the local daemon's link to the host.
    fn set_enabled(
        &self,
        host_id: &str,
        enabled: bool,
    ) -> impl Future<Output = Result<(), String>> + Send;
    /// The local daemon's host name, the host's label for it.
    fn own_name(&self) -> Option<String>;
}
