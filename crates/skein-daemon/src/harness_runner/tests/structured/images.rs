//! A prompt with images (#1170): what reaches the session, and the echo the
//! update stream gets, which never carries their data.

use skein_proto::harness_update::{ContentBlock, HarnessUpdate};
use skein_proto::request::PromptImage;
use skein_proto::structured::StructuredStreamItem;

use super::stream::{Seen, labels, watch};
use super::*;
use crate::prompt_delivery::RefusalCode;

const FIRST: &str = "Rmlyc3RJbWFn"; // 9 bytes
const SECOND: &str = "U2Vjb25kSW0="; // 8 bytes

fn images() -> Vec<PromptImage> {
    [("image/png", FIRST), ("image/webp", SECOND)]
        .map(|(mime_type, data)| PromptImage {
            mime_type: mime_type.to_owned(),
            data: data.to_owned(),
        })
        .to_vec()
}

fn echoed(seen: &Seen) -> Vec<ContentBlock> {
    seen.lock()
        .iter()
        .filter_map(|item| match item {
            StructuredStreamItem::Update {
                update: HarnessUpdate::UserMessageChunk(c),
                ..
            } => {
                assert_eq!(c.message_id, None);
                assert_eq!(c.parent_tool_call_id, None);
                Some(c.content.clone())
            }
            _ => None,
        })
        .collect()
}

fn image_block(mime_type: &str, size: u64) -> ContentBlock {
    ContentBlock::Image {
        data: String::new(),
        mime_type: mime_type.to_owned(),
        uri: None,
        size: Some(size),
    }
}

fn turn_ends(seen: &Seen) -> usize {
    labels(seen)
        .iter()
        .filter(|l| l.starts_with("turn "))
        .count()
}

fn assert_no_data(seen: &Seen) {
    let all = serde_json::to_string(&*seen.lock()).unwrap();
    assert!(!all.contains(FIRST) && !all.contains(SECOND), "{all}");
}

#[test]
fn the_echo_is_the_text_then_one_block_per_image_without_data() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", "look", images()));

    assert_eq!(*state.handle(0).prompts.lock(), ["look"]);
    assert_eq!(*state.handle(0).images.lock(), [images()]);
    assert_eq!(
        echoed(&seen),
        [
            ContentBlock::Text {
                text: "look".to_owned()
            },
            image_block("image/png", 9),
            image_block("image/webp", 8),
        ]
    );
    assert_no_data(&seen);
}

#[test]
fn an_image_only_prompt_echoes_no_text_block() {
    let (fx, _state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", " \n", images()));
    assert_eq!(
        echoed(&seen),
        [image_block("image/png", 9), image_block("image/webp", 8)]
    );
}

#[test]
fn a_prompt_of_several_chunks_opens_one_turn() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", "look", images()));
    // An end that is no stop publishes one `turn_ended` per turn still open.
    state.events(0).ended(SessionEnd {
        exit_code: Some(1),
        reason: EndReason::Exited,
    });
    assert_eq!(turn_ends(&seen), 1, "{:?}", labels(&seen));
}

#[test]
fn one_turn_end_closes_a_prompt_with_images() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", "look", images()));
    state
        .events(0)
        .prompt_finished(1, Ok("end_turn".to_owned()));
    state.events(0).ended(SessionEnd {
        exit_code: Some(1),
        reason: EndReason::Exited,
    });
    assert_eq!(turn_ends(&seen), 1, "{:?}", labels(&seen));
}

/// The whole way: the daemon's delivery worker, its real env and the port.
#[test]
fn the_delivery_worker_hands_the_images_to_the_session() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    // The fixture has no resource bundle: say the review tools are there.
    fx.daemon.phase.spawned("h1", "r1", true);
    fx.daemon.phase.claude_attached("h1");
    fx.daemon
        .phase
        .client_input("h1", None, ClientPhaseInput::LaunchSignal);

    let mut bad = images();
    bad[1].mime_type = "image/svg+xml".to_owned();
    let refused = fx
        .daemon
        .delivery
        .send_manual("h1", "look", bad)
        .expect_err("a bad image");
    assert_eq!(refused.code, RefusalCode::BadImage);
    assert!(state.handle(0).prompts.lock().is_empty());
    assert_eq!(labels(&seen), ["started adapter-1"], "nothing published");

    fx.daemon
        .delivery
        .send_manual("h1", "look", images())
        .unwrap();
    assert_eq!(*state.handle(0).prompts.lock(), ["look"]);
    assert_eq!(*state.handle(0).images.lock(), [images()]);
    assert_eq!(echoed(&seen).len(), 3);
    assert_no_data(&seen);
}
