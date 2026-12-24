//! Calls the daemon makes of this client (#797): a design verb, the unsaved
//! buffers question, a screenshot. The client takes the receiver once and
//! answers each [`IncomingCall`]; an unanswered one never leaves the daemon
//! waiting.

use skein_proto::Response;
use skein_proto::wire::{
    CLIENT_DROPPED_CALL as DROPPED, CLIENT_NOT_ANSWERING as NOT_ANSWERED, ClientCall,
    encode_client_reply,
};
use tokio::sync::mpsc::{self, WeakUnboundedSender};

use crate::client::Client;
use crate::frame_io::encode_frame;
use crate::state::Shared;

/// Queue of frames for the writer task.
pub type FrameTx = mpsc::UnboundedSender<Vec<u8>>;

/// A call from the daemon, waiting for this client's answer. It does not keep
/// the connection open: dropping the last `Client` closes it, answered or not.
#[derive(Debug)]
pub struct IncomingCall {
    pub call: ClientCall,
    channel: u32,
    /// Weak, so an unanswered call does not keep the writer alive.
    tx: WeakUnboundedSender<Vec<u8>>,
    answered: bool,
}

impl IncomingCall {
    pub(crate) fn new(call: ClientCall, channel: u32, tx: &FrameTx) -> Self {
        Self {
            call,
            channel,
            tx: tx.downgrade(),
            answered: false,
        }
    }

    /// Answers the call. A connection that has closed meanwhile makes this a
    /// no-op.
    #[allow(clippy::needless_pass_by_value)] // the API takes ownership
    pub fn reply(mut self, response: Response) {
        self.send(&response);
    }

    fn send(&mut self, response: &Response) {
        self.answered = true;
        let (kind, payload) = encode_client_reply(response);
        if let Some(tx) = self.tx.upgrade() {
            let _ = tx.send(encode_frame(kind, self.channel, &payload));
        }
    }
}

impl Drop for IncomingCall {
    fn drop(&mut self) {
        if !self.answered {
            self.send(&Err(DROPPED.to_string()));
        }
    }
}

/// Answers a call frame that could not be parsed or has nobody to go to.
pub(crate) fn refuse(tx: &FrameTx, channel: u32, message: &str) {
    let (kind, payload) = encode_client_reply(&Err(message.to_string()));
    let _ = tx.send(encode_frame(kind, channel, &payload));
}

/// Receives the daemon's calls. Ends (`None`) when the connection closes.
pub struct CallReceiver {
    rx: mpsc::UnboundedReceiver<IncomingCall>,
}

impl CallReceiver {
    pub async fn recv(&mut self) -> Option<IncomingCall> {
        self.rx.recv().await
    }
}

impl Shared {
    fn take_calls(&self) -> Option<CallReceiver> {
        let mut st = self.lock();
        if st.closed || st.calls_taken {
            return None;
        }
        st.calls_taken = true;
        let (tx, rx) = mpsc::unbounded_channel();
        st.calls = Some(tx);
        Some(CallReceiver { rx })
    }

    /// Hands a call to the receiver, or answers it with an error when there
    /// is none (never taken, dropped, or the connection ended).
    pub(crate) fn deliver_call(&self, call: ClientCall, channel: u32, writer: &FrameTx) {
        let incoming = IncomingCall::new(call, channel, writer);
        let sender = self.lock().calls.clone();
        let undelivered = match sender {
            Some(tx) => tx.send(incoming).err().map(|e| e.0),
            None => Some(incoming),
        };
        if let Some(call) = undelivered {
            call.reply(Err(NOT_ANSWERED.to_string()));
        }
    }
}

impl Client {
    /// Takes the receiver of the daemon's calls. Only the first call gets
    /// it; until then (and after it is dropped) calls are answered with an
    /// error. `None` once taken or after the connection closed.
    #[must_use]
    pub fn take_calls(&self) -> Option<CallReceiver> {
        self.inner.shared.take_calls()
    }
}
