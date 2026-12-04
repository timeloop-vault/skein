//! Asking every capable client one agent request (#797), and combining what
//! they answer.
//!
//! A [`Leg`] is one client's pending answer: the local one is built by
//! `AgentApiState` (its pending map owns the webview's reply path), a peer's
//! by [`ClientRouter::peer_legs`]. [`first_success`] and [`all_answers`] are
//! the two ways to combine them. Dropping either future drops every leg, and
//! each leg removes its own pending entry on drop.

use std::time::Duration;

use futures_util::FutureExt;
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use serde_json::Value;
use skein_proto::request::Reply;
use skein_proto::wire::{
    CLIENT_DROPPED_CALL, CLIENT_NO_WINDOW, CLIENT_NOT_ANSWERING, Capability, ClientCall,
};

use super::{ClientRouter, Responder};

/// The error when no client can answer at all.
pub const NO_WEBVIEW: &str = "no webview is listening for agent requests";

/// One client's pending answer to an agent request.
pub struct Leg<'a> {
    /// Names the client in a combined error.
    pub label: String,
    /// Which client the leg asks.
    pub responder: Responder,
    pub fut: BoxFuture<'a, Result<Value, String>>,
}

/// Whether a failed request's message is about reaching a client (none
/// listening, a timeout, a disconnect, a client that cannot answer calls)
/// rather than the client refusing it.
#[must_use]
pub fn is_unavailable(message: &str) -> bool {
    message.contains("no webview is listening")
        || message.contains("timed out after")
        || message.contains("dropped the request")
        || message.contains("client disconnected")
        || message.contains(CLIENT_NO_WINDOW)
        || message.contains(CLIENT_NOT_ANSWERING)
        || message.contains(CLIENT_DROPPED_CALL)
}

impl ClientRouter {
    /// One leg per connected peer that announced `capability`, in connection
    /// order, each calling it with `kind` and `args` for up to `timeout`.
    #[must_use]
    pub fn peer_legs(
        &self,
        capability: Capability,
        kind: &str,
        args: &Value,
        timeout: Duration,
    ) -> Vec<Leg<'static>> {
        self.peers_with(capability)
            .into_iter()
            .map(|peer| {
                let label = peer.label();
                let peer_id = peer.id;
                let call = ClientCall::Agent {
                    id: uuid::Uuid::new_v4().to_string(),
                    kind: kind.to_owned(),
                    args: args.clone(),
                };
                let fut = async move {
                    match peer.call(call, timeout).await {
                        Ok(Ok(Reply::Json(value))) => Ok(value),
                        Ok(Ok(Reply::Bytes(_))) => {
                            Err("the client answered with bytes instead of JSON".to_owned())
                        }
                        Ok(Err(message)) => Err(message),
                        Err(e) => Err(e.to_string()),
                    }
                }
                .boxed();
                Leg {
                    label,
                    responder: Responder::Peer(peer_id),
                    fut,
                }
            })
            .collect()
    }
}

/// The first answer that is Ok. When every leg fails: with one leg its own
/// message, with several the message of a client that refused the request (it
/// is the answer the caller can act on), else every failure, labelled.
///
/// # Errors
/// No legs ([`NO_WEBVIEW`]), or every leg failed.
pub async fn first_success(legs: Vec<Leg<'_>>) -> Result<Value, String> {
    first_success_with_responder(legs)
        .await
        .map(|(_, value)| value)
}

/// [`first_success`], also naming the client that answered.
///
/// # Errors
/// As [`first_success`].
pub async fn first_success_with_responder(
    legs: Vec<Leg<'_>>,
) -> Result<(Responder, Value), String> {
    if legs.is_empty() {
        return Err(NO_WEBVIEW.to_owned());
    }
    let single = legs.len() == 1;
    let mut pending: FuturesUnordered<_> = legs.into_iter().enumerate().map(tag).collect();
    let mut failures: Vec<(String, String)> = Vec::new();
    while let Some((_, label, responder, outcome)) = pending.next().await {
        match outcome {
            Ok(value) => return Ok((responder, value)),
            Err(message) => failures.push((label, message)),
        }
    }
    if single {
        return Err(failures.remove(0).1);
    }
    if let Some((label, message)) = failures.iter().find(|(_, m)| !is_unavailable(m)) {
        return Err(format!("{label}: {message}"));
    }
    Err(failures
        .iter()
        .map(|(label, message)| format!("{label}: {message}"))
        .collect::<Vec<_>>()
        .join("; "))
}

/// Every leg's answer, in leg order. The first failure ends the wait.
///
/// # Errors
/// No legs ([`NO_WEBVIEW`]), or any leg failed, timed out or disconnected: the
/// message names the client when there is more than one.
pub async fn all_answers(legs: Vec<Leg<'_>>) -> Result<Vec<Value>, String> {
    if legs.is_empty() {
        return Err(NO_WEBVIEW.to_owned());
    }
    let single = legs.len() == 1;
    let mut pending: FuturesUnordered<_> = legs.into_iter().enumerate().map(tag).collect();
    let mut answers: Vec<(usize, Value)> = Vec::new();
    while let Some((index, label, _, outcome)) = pending.next().await {
        match outcome {
            Ok(value) => answers.push((index, value)),
            Err(message) if single => return Err(message),
            Err(message) => return Err(format!("{label}: {message}")),
        }
    }
    answers.sort_by_key(|(index, _)| *index);
    Ok(answers.into_iter().map(|(_, value)| value).collect())
}

type Tagged = (usize, String, Responder, Result<Value, String>);

/// A leg's future that also yields its label, responder and position.
fn tag((index, leg): (usize, Leg<'_>)) -> BoxFuture<'_, Tagged> {
    let Leg {
        label,
        responder,
        fut,
    } = leg;
    async move {
        let outcome = fut.await;
        (index, label, responder, outcome)
    }
    .boxed()
}
