//! A prompt with images (#1170) through the deliverer, against the fake env.

#![allow(clippy::assert_is_empty)]

use skein_proto::harness_kind::HarnessKind;
use skein_proto::request::PromptImage;

use super::core::{DeliveryCore, DeliveryEvent, Reply};
use super::env::UnreadMail;
use super::gate::RefusalCode;
use super::mail::Mail;
use super::send::{SendOpts, SendStart, Sender};
use super::test_support::{Fake, T0, fake};
use crate::harness_phase::ActivityPhase;

const ID: &str = "h1";

fn image(mime_type: &str, data: &str) -> PromptImage {
    PromptImage {
        mime_type: mime_type.to_owned(),
        data: data.to_owned(),
    }
}

fn two() -> Vec<PromptImage> {
    vec![image("image/png", "QUJD"), image("image/jpeg", "REVG")]
}

fn manual(core: &mut DeliveryCore, e: &mut Fake, body: &str, images: Vec<PromptImage>) -> Reply {
    let ev = DeliveryEvent::Manual {
        harness_id: ID.to_owned(),
        body: body.to_owned(),
        images,
    };
    core.handle(e, ev, T0)
}

fn refused(reply: Reply) -> RefusalCode {
    match reply {
        Reply::Manual(Err(r)) => r.code,
        other => panic!("not refused: {other:?}"),
    }
}

fn nothing_went_out(core: &DeliveryCore, e: &Fake) {
    assert!(e.structured.is_empty());
    assert!(e.structured_images.is_empty());
    assert!(e.writes.is_empty());
    assert_eq!(e.submitted, 0);
    assert_eq!(core.next_deadline(), None);
}

#[test]
fn a_structured_prompt_carries_its_text_and_images_in_order() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    assert!(matches!(
        manual(&mut c, &mut e, "look", two()),
        Reply::Manual(Ok(()))
    ));
    assert_eq!(e.structured, ["look"]);
    assert_eq!(e.structured_images, [two()]);
    assert!(e.writes.is_empty());
    assert_eq!(e.submitted, 1);
}

#[test]
fn an_image_only_prompt_is_accepted() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    assert!(matches!(
        manual(&mut c, &mut e, "", two()),
        Reply::Manual(Ok(()))
    ));
    assert_eq!(e.structured, [""]);
    assert_eq!(e.structured_images, [two()]);
}

#[test]
fn blank_text_without_images_is_sent_as_before() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    assert!(matches!(
        manual(&mut c, &mut e, "  ", Vec::new()),
        Reply::Manual(Ok(()))
    ));
    assert_eq!(e.structured, ["  "]);
    assert_eq!(e.structured_images, [Vec::new()]);
}

#[test]
fn a_bad_image_sends_nothing_at_all() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    let mut images = two();
    images.push(image("image/bmp", "QUJD"));
    assert_eq!(
        refused(manual(&mut c, &mut e, "look", images)),
        RefusalCode::BadImage
    );
    nothing_went_out(&c, &e);
}

#[test]
fn a_gate_refusal_of_a_prompt_with_images_sends_nothing() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    e.set_phase(|p| p.phase = ActivityPhase::Running);
    assert_eq!(
        refused(manual(&mut c, &mut e, "look", two())),
        RefusalCode::NotAtStoppingPoint
    );
    nothing_went_out(&c, &e);
}

#[test]
fn images_to_a_pty_harness_are_refused_and_nothing_is_pasted() {
    let mut e = fake(HarnessKind::Claude);
    e.facts.bracketed_paste = true;
    let mut c = DeliveryCore::new();
    let Reply::Manual(Err(r)) = manual(&mut c, &mut e, "look", two()) else {
        panic!("not refused");
    };
    assert_eq!(r.code, RefusalCode::BadImage);
    assert_eq!(r.reason, "images can only be sent in structured mode");
    nothing_went_out(&c, &e);
}

#[test]
fn a_plain_begin_passes_no_images() {
    let (mut s, mut e) = (Sender::new(), Fake::structured_fake());
    let opts = SendOpts {
        automatic: true,
        released_by_user: false,
    };
    assert_eq!(s.begin(&mut e, ID, "nudge", opts, T0), SendStart::Pasted);
    assert_eq!(e.structured_images, [Vec::new()]);
}

#[test]
fn a_mail_nudge_passes_no_images() {
    let (mut m, mut s, mut e) = (Mail::new(), Sender::new(), Fake::structured_fake());
    e.unread = Some(UnreadMail {
        count: 1,
        from: Vec::new(),
        notices: 0,
    });
    m.automatic(&mut s, &mut e, ID, T0);
    assert_eq!(e.structured.len(), 1);
    assert_eq!(e.structured_images, [Vec::new()]);
}

#[test]
fn a_context_nudge_passes_no_images() {
    let (mut c, mut e) = (DeliveryCore::new(), Fake::structured_fake());
    e.context.limit = Some(100);
    e.context_row = Some((2, 150));
    e.mark = Some(super::context_nudge::Mark {
        last_row_id: Some(1),
        armed: true,
    });
    let ev = DeliveryEvent::Transition {
        harness_id: ID.to_owned(),
        from: ActivityPhase::Running,
        to: ActivityPhase::Waiting,
    };
    c.handle(&mut e, ev, T0);
    while let Some(due) = c.next_deadline().filter(|d| *d <= T0 + 60_000) {
        c.on_timer(&mut e, due);
    }
    assert_eq!(e.structured.len(), 1, "the nudge went out");
    assert_eq!(e.structured_images, [Vec::new()]);
}
