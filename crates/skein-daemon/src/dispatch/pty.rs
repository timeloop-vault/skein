//! The PTY group (#794): what the `pty_*` Tauri commands did. Write, resize
//! and redraw are plain functions in the app (#171: keystroke order to a PTY
//! stays FIFO), so their arms never await anything that can yield and they
//! complete under `DaemonLink::request_now`. Only the opencode scan, which
//! takes tens of milliseconds, goes to the blocking pool.

use skein_proto::Response;
use skein_proto::request::PtyRequest;

use super::{Dispatcher, blocking, json};
use crate::pty::opencode::scan_opencode_dto;

pub(super) async fn dispatch(d: &Dispatcher, request: PtyRequest) -> Response {
    match request {
        PtyRequest::Write {
            id,
            data,
            attach_id,
        } => json(
            &d.pty
                .write_from(&id, attach_id, data.as_bytes())
                .map_err(|e| e.to_string())?,
        ),
        PtyRequest::Resize {
            id,
            rows,
            cols,
            attach_id,
        } => {
            d.pty
                .resize_from(&id, attach_id, rows, cols)
                .map_err(|e| e.to_string())?;
            // The size a view has set on the PTY (#842): only its owner's.
            if let Some(grid) = attach_id.and_then(|v| d.pty.owner_size(&id, v)) {
                d.harness_runner.note_view_size(&id, grid);
            }
            json(&())
        }
        PtyRequest::RequestRedraw { id, attach_id } => json(&d.pty.request_redraw(&id, attach_id)),
        PtyRequest::ScanOpencode { id } => {
            let pty = d.pty.clone();
            json(&blocking(move || Ok(pty.pid(&id).and_then(scan_opencode_dto))).await?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &PtyRequest) -> bool {
    match request {
        PtyRequest::ScanOpencode { .. } => true,
        PtyRequest::Write { .. } | PtyRequest::Resize { .. } | PtyRequest::RequestRedraw { .. } => {
            false
        }
    }
}
