//! What [`images::check`](super::images::check) accepts (#1170), and that no
//! image data shows up in a `Debug` print.

use skein_proto::Request;
use skein_proto::request::{DeliveryRequest, PromptImage};

use super::core::DeliveryEvent;
use super::gate::RefusalCode;
use super::images::{IMAGE_TYPES, MAX_IMAGE_BASE64_BYTES, check, decoded_len};

const COUNT: &str = "at most 5 images per message";
const TYPE: &str = "this image type is not accepted (use PNG, JPEG, GIF or WebP)";
const LARGE: &str = "an image is too large (5 MB at most)";
const BASE64: &str = "an image is empty or not valid base64";

fn image(mime_type: &str, data: &str) -> PromptImage {
    PromptImage {
        mime_type: mime_type.to_owned(),
        data: data.to_owned(),
    }
}

fn png(data: &str) -> PromptImage {
    image("image/png", data)
}

fn reason(images: &[PromptImage]) -> String {
    let r = check(images).expect_err("should refuse");
    assert_eq!(r.code, RefusalCode::BadImage);
    r.reason
}

#[test]
fn five_images_are_accepted_and_six_refused() {
    assert_eq!(check(&[]), Ok(()));
    assert_eq!(check(&vec![png("QUJD"); 5]), Ok(()));
    assert_eq!(reason(&vec![png("QUJD"); 6]), COUNT);
}

#[test]
fn only_the_four_image_types_are_accepted() {
    assert_eq!(
        IMAGE_TYPES,
        ["image/png", "image/jpeg", "image/gif", "image/webp"]
    );
    for mime in IMAGE_TYPES {
        assert_eq!(check(&[image(mime, "QUJD")]), Ok(()), "{mime}");
    }
    for mime in ["image/svg+xml", "image/bmp", ""] {
        assert_eq!(reason(&[image(mime, "QUJD")]), TYPE, "{mime:?}");
    }
    // One bad image refuses the whole prompt.
    assert_eq!(reason(&[png("QUJD"), image("image/bmp", "QUJD")]), TYPE);
}

#[test]
fn the_size_limit_is_five_million_base64_characters() {
    assert_eq!(MAX_IMAGE_BASE64_BYTES, 5_000_000);
    assert_eq!(check(&[png(&"A".repeat(5_000_000))]), Ok(()));
    assert_eq!(reason(&[png(&"A".repeat(5_000_004))]), LARGE);
}

#[test]
fn what_is_not_padded_standard_base64_is_refused() {
    for data in [
        "",
        "QU!D",
        "QUJ-",
        "QUJD\n",
        "QQ",
        "QQ=",
        "QUJD=",
        "Q===",
        "data:image/png;base64,QUJD",
    ] {
        assert_eq!(reason(&[png(data)]), BASE64, "{data:?}");
    }
}

#[test]
fn decoded_len_counts_each_padding_length() {
    assert_eq!(decoded_len(""), 0);
    assert_eq!(decoded_len("QUJD"), 3);
    assert_eq!(decoded_len("QUI="), 2);
    assert_eq!(decoded_len("QQ=="), 1);
    assert_eq!(decoded_len("QUJDQQ=="), 4);
}

#[test]
fn debug_prints_of_a_prompt_with_images_leave_the_data_out() {
    const SECRET: &str = "U0VDUkVUU0VDUkVU";
    let request = Request::Delivery(DeliveryRequest::SendPrompt {
        harness_id: "h".to_owned(),
        body: "look".to_owned(),
        images: vec![png(SECRET)],
    });
    let event = DeliveryEvent::Manual {
        harness_id: "h".to_owned(),
        body: "look".to_owned(),
        images: vec![png(SECRET)],
    };
    for printed in [
        format!("{:?}", png(SECRET)),
        format!("{request:?}"),
        format!("{request:#?}"),
        format!("{event:?}"),
        format!("{event:#?}"),
    ] {
        assert!(!printed.contains(SECRET), "{printed}");
        assert!(printed.contains("data_len"), "{printed}");
    }
}
