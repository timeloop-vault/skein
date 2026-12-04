//! Asking the clients (#797): what the agent API puts to whoever can answer,
//! now through the [`ClientRouter`] instead of one fixed webview.
//!
//! The local client's leg uses the pending map in `state.rs` (the webview
//! answers through `agent_request_complete`); a socket peer's leg is a
//! `ClientCall::Agent` the router tracks itself.

use std::time::Duration;

use futures_util::FutureExt;
use serde_json::Value;
use skein_proto::wire::{Capability, agent_capability};

use super::state::{AgentApiState, AgentRequest};
use crate::client_router::{Leg, NO_WEBVIEW, Responder, all_answers, first_success_with_responder};

impl AgentApiState {
    /// Whether some client can answer a request needing `capability` right
    /// now: the attached local client or a peer that announced it. In a unit
    /// test, a test frontend counts as one.
    #[must_use]
    pub fn has_client_for(&self, capability: Capability) -> bool {
        #[cfg(test)]
        if self.test_frontend.lock().is_some() {
            return true;
        }
        self.clients
            .as_ref()
            .is_some_and(|c| c.has_client_for(capability))
    }

    /// Whether some client mounts harness views (the attached local client or
    /// an `app` peer), so a harness opened now gets spawned by a view.
    /// A tray or CLI peer has no views. A test frontend counts as one.
    #[must_use]
    pub fn has_view_client(&self) -> bool {
        #[cfg(test)]
        if self.test_frontend.lock().is_some() {
            return true;
        }
        self.clients.as_ref().is_some_and(|c| c.has_view_client())
    }

    /// Ask the clients that can answer `kind` and return the first answer
    /// that is Ok: the `design.*` verbs.
    ///
    /// Every other signal in this module is one-way; this one is different on
    /// purpose, the caller needs the answer to proceed, so no client, a
    /// timeout or a disconnect is a loud `Err`. When all fail, the error is the
    /// one client's own, or the refusal of the client that refused, or every
    /// failure labelled (see `client_router::ask`). If the returned future is
    /// dropped, every pending entry is cleaned up, via `PendingRequestGuard`
    /// for the local client and the router's call guard for a peer.
    ///
    /// In a test with [`Self::set_test_frontend`] set, this answers straight
    /// from that hook and touches no client.
    ///
    /// # Errors
    /// An unknown `kind`, no capable client, or every client failed.
    pub async fn request_frontend(
        &self,
        kind: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.request_frontend_from(kind, args, timeout)
            .await
            .map(|(_, value)| value)
    }

    /// [`Self::request_frontend`], also naming the client that answered, for
    /// a caller that must talk to that same client next (a screenshot). A
    /// test frontend answers as [`Responder::Local`].
    ///
    /// # Errors
    /// As [`Self::request_frontend`].
    pub async fn request_frontend_from(
        &self,
        kind: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<(Responder, Value), String> {
        #[cfg(test)]
        if let Some(f) = self.test_frontend.lock().as_ref() {
            return f(kind, &args).map(|value| (Responder::Local, value));
        }
        first_success_with_responder(self.legs(kind, &args, timeout)?).await
    }

    /// Ask every client that can answer `kind` and return all the answers:
    /// `files.dirty`, where each client knows its own unsaved buffers. Any
    /// client failing, timing out or disconnecting is an `Err` naming it.
    ///
    /// # Errors
    /// An unknown `kind`, no capable client, or any client failed.
    pub async fn request_frontend_all(
        &self,
        kind: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Vec<Value>, String> {
        #[cfg(test)]
        if let Some(f) = self.test_frontend.lock().as_ref() {
            return f(kind, &args).map(|answer| vec![answer]);
        }
        all_answers(self.legs(kind, &args, timeout)?).await
    }

    /// One leg per candidate: the local client when attached, then each peer
    /// that announced the capability `kind` needs.
    fn legs(&self, kind: &str, args: &Value, timeout: Duration) -> Result<Vec<Leg<'_>>, String> {
        let capability =
            agent_capability(kind).ok_or_else(|| format!("unknown agent request kind {kind:?}"))?;
        let Some(clients) = self.clients.as_ref() else {
            return Err(NO_WEBVIEW.to_owned());
        };
        let mut legs = Vec::new();
        if clients.local_attached() {
            legs.push(self.local_leg(kind, args.clone(), timeout));
        }
        legs.extend(clients.peer_legs(capability, kind, args, timeout));
        Ok(legs)
    }

    /// The in-process client's leg: register, deliver through the seam, await
    /// the answer `agent_request_complete` brings.
    fn local_leg(&self, kind: &str, args: Value, timeout: Duration) -> Leg<'_> {
        let kind = kind.to_owned();
        let fut = async move {
            let Some(clients) = self.clients.as_ref() else {
                return Err(NO_WEBVIEW.to_owned());
            };
            let (id, rx) = self.register();
            if let Err(e) = clients.local().send(&AgentRequest {
                id: id.clone(),
                kind: kind.clone(),
                args,
            }) {
                self.pending_requests.lock().remove(&id);
                return Err(format!("{NO_WEBVIEW}: {e}"));
            }
            self.await_response(&id, rx, timeout, &kind).await
        }
        .boxed();
        Leg {
            label: "the app".to_owned(),
            responder: Responder::Local,
            fut,
        }
    }
}
