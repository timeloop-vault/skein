//! What a prompt's images must be (#1170), checked by the deliverer before
//! anything is sent. The client checks too; this is the authority. No image
//! data is ever logged or put in a reason.

use base64::Engine as _;
use skein_proto::request::PromptImage;

use super::gate::{Refusal, RefusalCode};

pub const MAX_IMAGES: usize = 5;
/// Per image, counted as base64.
pub const MAX_IMAGE_BASE64_BYTES: usize = 5_000_000;
pub const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// # Errors
/// The first failing check, as the user reads it.
pub fn check(images: &[PromptImage]) -> Result<(), Refusal> {
    let refuse = |reason: &str| {
        Err(Refusal {
            code: RefusalCode::BadImage,
            reason: reason.to_owned(),
        })
    };
    if images.len() > MAX_IMAGES {
        return refuse("at most 5 images per message");
    }
    for image in images {
        if !IMAGE_TYPES.contains(&image.mime_type.as_str()) {
            return refuse("this image type is not accepted (use PNG, JPEG, GIF or WebP)");
        }
        if image.data.len() > MAX_IMAGE_BASE64_BYTES {
            return refuse("an image is too large (5 MB at most)");
        }
        if image.data.is_empty()
            || base64::engine::general_purpose::STANDARD
                .decode(&image.data)
                .is_err()
        {
            return refuse("an image is empty or not valid base64");
        }
    }
    Ok(())
}

/// The byte count `data` (base64) decodes to, without decoding it.
pub fn decoded_len(data: &str) -> u64 {
    let digits = data.trim_end_matches('=').len();
    u64::try_from(digits).map_or(u64::MAX, |n| n / 4 * 3 + n % 4 * 3 / 4)
}
