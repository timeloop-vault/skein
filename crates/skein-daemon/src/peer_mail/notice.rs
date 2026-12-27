//! What is said about a message that will not arrive: the words for each code,
//! shared by the tool error and the notice, and the notice's one line. Nothing
//! here comes from the peer.

/// The daemon is no longer linked in either direction.
pub(super) const UNLINKED: &str = "unlinked";
/// The message's time was up.
pub(super) const EXPIRED: &str = "expired";

/// A final refusal's or the router's own `code` in words.
pub(crate) fn reason(code: &str) -> &'static str {
    match code {
        "not_found" => "the linked machine has no room or harness with that id",
        "archived" => "the recipient's room is archived",
        "cannot_read_mail" => "nothing at that address can read mail",
        "mail_disabled" => "the Mail tools are turned off on the linked machine",
        "duplicate_id" => "the linked machine already holds another message with this id",
        "invalid_id" => "the linked machine does not accept one of the ids in this message",
        "invalid_body" => "the linked machine does not accept this message body",
        "peer_scope" => "the linked machine does not allow this machine to send it mail",
        UNLINKED => "the link to that machine was removed",
        EXPIRED => "the 7 days it may wait are over",
        _ => "the linked machine refused it",
    }
}

/// The body of the notice; `to` is the qualified address.
pub(super) fn text(message_id: &str, to: &str, code: &str, may_be_delivered: bool) -> String {
    let fate = if may_be_delivered {
        "may have been delivered, but Skein got no confirmation and has stopped trying"
    } else {
        "was not delivered"
    };
    format!(
        "Your message {message_id} to {to} {fate}: {} ({code}).",
        reason(code)
    )
}
