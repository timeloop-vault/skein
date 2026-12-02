//! The fs group (#794): the Files overlay's commands, on the blocking pool
//! as before (#171).

use skein_proto::request::FsRequest;
use skein_proto::{Reply, Response};

use super::{Dispatcher, blocking, json};
use crate::fs::{list_dir_impl, read_file_text_impl, read_image_bytes_impl, write_file_text_impl};

pub(super) async fn dispatch(d: &Dispatcher, request: FsRequest) -> Response {
    let db = d.db.clone();
    match request {
        FsRequest::ListDir { path } => json(&blocking(move || list_dir_impl(&path, &db)).await?),
        FsRequest::ReadFileText { path } => {
            json(&blocking(move || read_file_text_impl(&path, &db)).await?)
        }
        FsRequest::ReadImageBytes { path } => {
            blocking(move || read_image_bytes_impl(&path, &db, skein_review::MAX_IMAGE_BYTES))
                .await
                .map(Reply::Bytes)
        }
        FsRequest::WriteFileText {
            path,
            content,
            expected_mtime_ms,
        } => json(
            &blocking(move || write_file_text_impl(&path, &content, expected_mtime_ms, &db))
                .await?,
        ),
    }
}
