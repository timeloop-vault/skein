//! `design.fetch` (#992): a paged, non-streaming read of one preview file,
//! answered by the loopback route's own serving logic ([`serve_path`]).

use skein_proto::Reply;
use skein_proto::Response;
use skein_proto::design_fetch::{DESIGN_FETCH_CHUNK, DesignFetchMeta, encode_design_fetch};

use super::Dispatcher;
use crate::design::entries::room_root;
use crate::design::{digest_bytes, serve_path};

/// One chunk of `path` starting at `offset`.
///
/// Every chunk re-reads and re-renders the file, so a file changing between
/// two chunks is possible; the digest of the whole served body is how the
/// client notices. A refused path is a normal reply (404, empty body), as the
/// loopback route answers; `path` arrives percent-decoded already.
pub(super) async fn fetch(
    d: &Dispatcher,
    room_id: &str,
    path: &str,
    query: Option<&str>,
    offset: u64,
) -> Response {
    room_root(&d.db, room_id)?;
    let token = d.preview.mint(room_id);
    let served = serve_path(&d.preview, &token, path, query).await;
    let total = served.body.len() as u64;
    if offset > total {
        return Err(format!("offset {offset} is past the end ({total} bytes)"));
    }
    // `offset <= total <= usize::MAX`, so the conversions hold.
    let start = usize::try_from(offset).unwrap_or(served.body.len());
    let end = served
        .body
        .len()
        .min(start.saturating_add(DESIGN_FETCH_CHUNK));
    let meta = DesignFetchMeta {
        status: served.status,
        content_type: Some(served.content_type.to_owned()),
        total_len: total,
        offset,
        digest: digest_bytes(&served.body),
    };
    Ok(Reply::Bytes(encode_design_fetch(
        &meta,
        &served.body[start..end],
    )))
}
