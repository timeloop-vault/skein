//! The `Reply::Bytes` payload of `design.fetch` (#992): one page of one
//! preview file. Pure codec, no I/O.
//!
//! Layout: a 4-byte big-endian length of the JSON meta, the JSON meta
//! ([`DesignFetchMeta`]), then the body chunk, to the end of the payload.

use serde::{Deserialize, Serialize};

/// Most body bytes in one reply.
pub const DESIGN_FETCH_CHUNK: usize = 1024 * 1024;

/// Largest meta a decoder accepts; the real one is a few hundred bytes.
pub const DESIGN_FETCH_MAX_META: usize = 16 * 1024;

/// What a reply says about the file and the chunk it carries. Only
/// `content_type` is carried of the headers; the standard ones
/// (Cache-Control, CORS, nosniff) belong to whoever serves HTTP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignFetchMeta {
    /// The HTTP status the loopback route would answer.
    pub status: u16,
    pub content_type: Option<String>,
    /// Length of the whole served body (after any rewrite).
    pub total_len: u64,
    /// Where in the body this chunk starts.
    pub offset: u64,
    /// Digest of the whole served body: a change between two chunks of one
    /// download shows as a different digest.
    pub digest: String,
}

/// Encode `meta` and one `body` chunk into a `Reply::Bytes` payload.
///
/// # Panics
/// Never in practice: the meta is plain data and always serializes.
#[must_use]
pub fn encode_design_fetch(meta: &DesignFetchMeta, body: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(meta).expect("meta serializes");
    let len = u32::try_from(json.len()).expect("meta is small");
    let mut out = Vec::with_capacity(4 + json.len() + body.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(body);
    out
}

/// Split a payload into its meta and body chunk.
///
/// # Errors
/// A truncated payload, a meta over [`DESIGN_FETCH_MAX_META`] or one that is
/// not valid.
pub fn decode_design_fetch(payload: &[u8]) -> Result<(DesignFetchMeta, &[u8]), String> {
    let (head, rest) = payload
        .split_first_chunk::<4>()
        .ok_or("design fetch reply is truncated")?;
    let len = u32::from_be_bytes(*head) as usize;
    if len > DESIGN_FETCH_MAX_META {
        return Err(format!("design fetch meta is too large ({len} bytes)"));
    }
    if rest.len() < len {
        return Err("design fetch reply is truncated".to_owned());
    }
    let (meta, body) = rest.split_at(len);
    let meta = serde_json::from_slice(meta).map_err(|e| format!("design fetch meta: {e}"))?;
    Ok((meta, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> DesignFetchMeta {
        DesignFetchMeta {
            status: 200,
            content_type: Some("text/plain; charset=utf-8".into()),
            total_len: 5,
            offset: 2,
            digest: "00000000000000ff".into(),
        }
    }

    #[test]
    fn the_bytes_are_pinned() {
        let json = r#"{"status":200,"contentType":"text/plain; charset=utf-8","totalLen":5,"offset":2,"digest":"00000000000000ff"}"#;
        let mut want = u32::try_from(json.len()).unwrap().to_be_bytes().to_vec();
        want.extend_from_slice(json.as_bytes());
        want.extend_from_slice(b"abc");
        assert_eq!(encode_design_fetch(&meta(), b"abc"), want);
        assert_eq!(DESIGN_FETCH_CHUNK, 1_048_576);
    }

    #[test]
    fn round_trips_including_an_empty_body_and_no_content_type() {
        let enc = encode_design_fetch(&meta(), b"abc");
        let (m, b) = decode_design_fetch(&enc).unwrap();
        assert_eq!((m, b), (meta(), &b"abc"[..]));
        let bare = DesignFetchMeta {
            content_type: None,
            ..meta()
        };
        let enc = encode_design_fetch(&bare, b"");
        let (m, b) = decode_design_fetch(&enc).unwrap();
        assert_eq!(m, bare);
        assert_eq!(b, b"");
    }

    #[test]
    fn rejects_truncated_oversized_and_invalid_meta() {
        assert!(decode_design_fetch(&[]).is_err());
        assert!(decode_design_fetch(&[0, 0, 0]).is_err());
        let full = encode_design_fetch(&meta(), b"");
        assert!(decode_design_fetch(&full[..full.len() - 1]).is_err());
        let huge = u32::try_from(DESIGN_FETCH_MAX_META + 1)
            .unwrap()
            .to_be_bytes();
        assert!(
            decode_design_fetch(&huge)
                .unwrap_err()
                .contains("too large")
        );
        let mut bad = 2u32.to_be_bytes().to_vec();
        bad.extend_from_slice(b"{}");
        assert!(decode_design_fetch(&bad).is_err());
    }
}
