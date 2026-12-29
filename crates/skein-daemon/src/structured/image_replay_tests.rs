//! A resume replays the user's images in full (#1170): their data is dropped
//! before the capped update log. Other images are left as they are.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::harness_update::{ContentBlock, HarnessUpdate, ToolCallContent};
use skein_proto::structured::StructuredStreamItem;

use super::stream::{LOG_CAP_BYTES, StructuredStream};
use super::translate::translate;
use crate::stream_sink::StreamSink;

fn tr(update: &Value) -> HarnessUpdate {
    translate(update["sessionUpdate"].as_str().unwrap(), update)
}

fn image(data: &str) -> Value {
    json!({"type": "image", "mimeType": "image/png", "data": data, "uri": "file:///a.png"})
}

fn user(data: &str) -> Value {
    json!({"sessionUpdate": "user_message_chunk", "content": image(data)})
}

fn block(data: &str, size: Option<u64>) -> ContentBlock {
    ContentBlock::Image {
        data: data.to_owned(),
        mime_type: "image/png".to_owned(),
        uri: Some("file:///a.png".to_owned()),
        size,
    }
}

#[test]
fn a_users_replayed_image_keeps_its_uri_and_size_but_no_data() {
    let HarnessUpdate::UserMessageChunk(c) = tr(&user("QUI=")) else {
        panic!("not a user chunk");
    };
    assert_eq!(c.content, block("", Some(2)));
}

#[test]
fn an_agents_image_and_a_tool_results_image_are_untouched() {
    for tag in ["agent_message_chunk", "agent_thought_chunk"] {
        let got = tr(&json!({"sessionUpdate": tag, "content": image("QUJD")}));
        let (HarnessUpdate::AgentMessageChunk(c) | HarnessUpdate::AgentThoughtChunk(c)) = got
        else {
            panic!("not a chunk");
        };
        assert_eq!(c.content, block("QUJD", None), "{tag}");
    }
    let got = tr(
        &json!({"sessionUpdate": "tool_call_update", "toolCallId": "tc",
        "content": [{"type": "content", "content": image("QUJD")}]}),
    );
    let HarnessUpdate::ToolCallUpdate(u) = got else {
        panic!("not a tool call update");
    };
    assert_eq!(
        u.content,
        Some(vec![ToolCallContent::Content {
            content: block("QUJD", None)
        }])
    );
}

struct Collect(Arc<Mutex<Vec<StructuredStreamItem>>>);

impl StreamSink<StructuredStreamItem> for Collect {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        self.0.lock().push(item);
        Ok(())
    }
}

#[test]
fn replayed_images_larger_than_the_log_leave_it_untruncated() {
    let data = "A".repeat(4_000_000);
    assert!(5 * data.len() > LOG_CAP_BYTES);
    let stream = Arc::new(StructuredStream::new());
    stream.session_starting("h1");
    for _ in 0..5 {
        stream.publish("h1", tr(&user(&data)));
    }
    stream.history_replayed("h1");
    stream.session_started("h1", "s1");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let _ = stream.attach("h1", Box::new(Collect(Arc::clone(&seen))));
    let seen = seen.lock();
    let Some(StructuredStreamItem::Attached { truncated, .. }) = seen.first() else {
        panic!("no attached item");
    };
    assert!(!truncated);
    let images = seen
        .iter()
        .filter(|item| {
            matches!(item, StructuredStreamItem::Update {
                update: HarnessUpdate::UserMessageChunk(c), ..
            } if c.content == block("", Some(3_000_000)))
        })
        .count();
    assert_eq!(images, 5);
    let begin = seen.iter().find_map(|item| match item {
        StructuredStreamItem::Update {
            update: HarnessUpdate::Unknown { tag, raw },
            ..
        } if tag == super::stream::HISTORY_BEGIN_TAG => Some(raw.clone()),
        _ => None,
    });
    assert_eq!(begin, Some(json!({"truncated": false})));
}
