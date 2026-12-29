//! The `session/prompt` line of a prompt with images (#1170). A text-only
//! prompt's params are pinned in `tests.rs`.

use serde_json::{Value, json};
use skein_proto::request::PromptImage;

use super::support::Fake;

fn images() -> Vec<PromptImage> {
    // The first is larger than a pipe's buffer.
    vec![
        PromptImage {
            mime_type: "image/png".to_owned(),
            data: "A".repeat(100_000),
        },
        PromptImage {
            mime_type: "image/gif".to_owned(),
            data: "QUJD".to_owned(),
        },
    ]
}

fn sent_params(text: &str) -> Value {
    let mut fake = Fake::new();
    let id = fake.conn.send_prompt("s1", text, images()).unwrap();
    let sent = fake.read();
    assert_eq!(sent["method"], "session/prompt");
    assert_eq!(sent["id"], id);
    sent["params"].clone()
}

fn image_blocks() -> Vec<Value> {
    images()
        .into_iter()
        .map(|i| json!({"type": "image", "mimeType": i.mime_type, "data": i.data}))
        .collect()
}

#[test]
fn the_text_block_comes_first_then_each_image_with_all_its_data() {
    let mut blocks = vec![json!({"type": "text", "text": "look"})];
    blocks.extend(image_blocks());
    assert_eq!(
        sent_params("look"),
        json!({"sessionId": "s1", "prompt": blocks})
    );
}

#[test]
fn blank_text_with_images_sends_no_text_block() {
    for text in ["", " \n "] {
        let params = sent_params(text);
        assert_eq!(params, json!({"sessionId": "s1", "prompt": image_blocks()}));
    }
}
