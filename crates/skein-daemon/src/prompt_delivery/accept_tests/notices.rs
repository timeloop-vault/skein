//! Delivery notices (#1112) through the real delivery path: their own
//! wording, and no sender.

use super::*;

impl Rig {
    /// A stored notice about this room's own mail, as the outbox writes it.
    fn notice(&self) {
        self.db
            .insert_harness_message(&HarnessMessageRow {
                id: "notice".into(),
                room_id: ROOM.into(),
                harness_id: HARNESS.into(),
                from_room_id: ROOM.into(),
                body: "not delivered".into(),
                created_ms: now_ms(),
                notice: Some("undeliverable".into()),
                about_message_id: Some("out-1".into()),
                ..Default::default()
            })
            .unwrap();
        self.api.notify_mail_changed(ROOM, HARNESS);
    }

    fn assert_no_further_writes(&self, n: usize) {
        self.barrier();
        std::thread::sleep(Duration::from_millis(300));
        self.barrier();
        assert_eq!(self.writes().len(), n, "{:?}", self.writes());
    }
}

#[test]
fn a_notice_nudges_a_waiting_harness_once_and_names_nobody() {
    let r = Rig::new(None);
    r.waiting();
    r.notice();
    r.wait_for_writes(2);
    let text = "You have 1 new delivery notice in Skein. Call read_messages.";
    assert_eq!(r.writes()[0], paste_bytes(text, false));
    assert_eq!(r.writes()[1], b"\r");
    r.api.notify_mail_changed(ROOM, HARNESS);
    r.assert_no_further_writes(2);
}

#[test]
fn a_notice_beside_unread_mail_nudges_once_more_with_both() {
    let r = Rig::new(None);
    r.waiting();
    r.mail(1);
    r.assert_delivered_once();
    // The nudge's turn starts, which settles it, and ends with the mail unread.
    r.phase.claude_event(HARNESS, &ClaudeEvent::AssistantTurn);
    r.notice();
    r.end_turn();
    r.wait_for_writes(4);
    let text = "You have 1 new message in Skein from room r1 and 1 delivery notice. \
                Call read_messages.";
    assert_eq!(r.writes()[2], paste_bytes(text, false));
    assert_eq!(r.writes()[3], b"\r");
    r.assert_no_further_writes(4);
}
