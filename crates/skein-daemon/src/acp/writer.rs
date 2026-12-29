//! The writing side: one thread (`skein-acp-write`) owns the agent's stdin and
//! writes the queued lines in order, so that no caller blocks on the pipe.

use std::io::Write;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};

use serde_json::Value;

use super::connection::{AcpError, Pending, Shared, lock};
use super::reader::Input;

/// Who hears how a line's write went.
pub(super) enum Kind {
    /// A request: a failure arrives where its reply would.
    Request(u64),
    /// A `session/prompt`: a failure is reported by the reader thread.
    Prompt(u64),
    /// A notification or a reply, with the caller if one may wait.
    Plain(Option<Sender<Result<(), AcpError>>>),
}

pub(super) enum Job {
    Line(Vec<u8>, Kind),
    /// The connection closed: end the thread.
    Close,
}

/// The sending end of the writer's queue. The thread ends when it is dropped.
pub(super) struct Queue(Sender<Job>);

impl Queue {
    pub(super) fn new() -> (Self, Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (Self(tx), rx)
    }

    /// An error when `msg` will never be written; `kind` then hears nothing.
    pub(super) fn push(&self, msg: &Value, kind: Kind) -> Result<(), AcpError> {
        let mut line = serde_json::to_vec(msg).map_err(|e| AcpError::Protocol(e.to_string()))?;
        line.push(b'\n');
        self.0
            .send(Job::Line(line, kind))
            .map_err(|_| AcpError::Closed)
    }

    pub(super) fn close(&self) {
        let _ = self.0.send(Job::Close);
    }
}

/// After one failed write nothing more is written: a line may have gone out in
/// part, so the next one would not be read as a message.
pub(super) fn run_writer<W: Write>(
    shared: &Shared,
    mut writer: W,
    jobs: &Receiver<Job>,
    reader: &SyncSender<Input>,
) {
    let mut broken: Option<AcpError> = None;
    while let Ok(Job::Line(line, kind)) = jobs.recv() {
        // A request that timed out, or one the close already answered.
        if let Kind::Request(id) | Kind::Prompt(id) = &kind
            && !lock(&shared.state).pending.contains_key(id)
        {
            continue;
        }
        let result = match &broken {
            Some(error) => Err(error.clone()),
            None => writer
                .write_all(&line)
                .and_then(|()| writer.flush())
                .map_err(|e| AcpError::Io(e.to_string())),
        };
        if let Err(error) = &result
            && broken.is_none()
        {
            tracing::debug!("acp: a write to the agent failed: {error}");
            broken = Some(error.clone());
        }
        match (kind, result) {
            (Kind::Plain(Some(caller)), result) => {
                let _ = caller.send(result);
            }
            (Kind::Request(id), Err(error)) => {
                let pending = lock(&shared.state).pending.remove(&id);
                if let Some(Pending::Blocking(tx, _)) = pending {
                    let _ = tx.send(Err(error));
                }
            }
            (Kind::Prompt(id), Err(error)) => {
                // Fails when the reader is gone, which reported it itself.
                let _ = reader.send(Input::PromptUnsent(id, error));
            }
            _ => {}
        }
    }
}
