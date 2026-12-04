use serde_json::{Value, json};

use super::error::WireError;
use super::frame::FrameKind;
use crate::request::{Reply, Response};

/// The frame kind and payload that carry a response. `Ok(Bytes)` is a raw
/// `ResponseBytes` frame; the rest is a JSON envelope, `{"ok": v}` or
/// `{"err": "message"}`.
#[must_use]
pub fn encode_response(response: &Response) -> (FrameKind, Vec<u8>) {
    match response {
        Ok(Reply::Bytes(b)) => (FrameKind::ResponseBytes, b.clone()),
        Ok(Reply::Json(v)) => (FrameKind::ResponseJson, envelope(&json!({ "ok": v }))),
        Err(message) => (
            FrameKind::ResponseJson,
            envelope(&json!({ "err": message })),
        ),
    }
}

fn envelope(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_else(|_| br#"{"err":"unserializable response"}"#.to_vec())
}

/// The inverse of [`encode_response`].
///
/// # Errors
/// `WrongKind` for a non-response frame; `BadJson` when the envelope is
/// neither `{"ok": ..}` nor `{"err": "<string>"}`.
pub fn decode_response(kind: FrameKind, payload: &[u8]) -> Result<Response, WireError> {
    match kind {
        FrameKind::ResponseBytes => Ok(Ok(Reply::Bytes(payload.to_vec()))),
        FrameKind::ResponseJson => {
            let mut v: Value = serde_json::from_slice(payload)?;
            let Some(obj) = v.as_object_mut() else {
                return Err(bad("response envelope is not an object"));
            };
            if let Some(ok) = obj.remove("ok") {
                return Ok(Ok(Reply::Json(ok)));
            }
            match obj.remove("err") {
                Some(Value::String(s)) => Ok(Err(s)),
                _ => Err(bad("response envelope has neither ok nor a string err")),
            }
        }
        other => Err(WireError::WrongKind(other)),
    }
}

fn bad(msg: &str) -> WireError {
    WireError::BadJson(<serde_json::Error as serde::de::Error>::custom(msg))
}
