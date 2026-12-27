//! Where the router's notices go, replaceable in tests.

/// One harness's mailbox.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mailbox {
    pub room_id: String,
    pub harness_id: String,
}

/// The sender's side of a notice.
pub trait SenderInbox: Send + Sync {
    /// Who is told about mail `from_room_id` sent: the sending harness while
    /// it is in that room, else the room's lead harness. `None`: nobody, and
    /// only the outbox row changes. Blocking.
    ///
    /// # Errors
    /// The db's message; the router leaves the row queued and asks again.
    fn recipient(
        &self,
        from_room_id: &str,
        from_harness_id: Option<&str>,
    ) -> Result<Option<Mailbox>, String>;

    /// A notice landed in `mailbox`. Called with no lock held.
    fn changed(&self, mailbox: &Mailbox);
}
