//! The reading side: `skein-acp-pump` only reads lines, `skein-acp-read`
//! routes them and runs every [`AcpHandler`] callback. They are two threads so
//! that a failed prompt write can be reported there while no line arrives.

use std::io::{BufRead, BufReader, Read};
use std::sync::Weak;
use std::sync::mpsc::{Receiver, SyncSender};

use serde_json::Value;

use super::connection::{AcpError, AcpHandler, CloseReason, Pending, Shared, lock};
use super::wire::{
    ElicitationOutcome, ElicitationRequest, INVALID_PARAMS, Incoming, METHOD_NOT_FOUND,
    PermissionOutcome, PermissionRequest, error_msg, parse_incoming, result_msg,
};
use super::writer::{Kind, Queue};

/// What the reader thread takes, in order.
pub(super) enum Input {
    Line(Vec<u8>),
    /// The write of this `session/prompt` failed.
    PromptUnsent(u64, AcpError),
    End(CloseReason),
}

pub(super) fn run_reader(
    shared: &Shared,
    queue: &Weak<Queue>,
    input: &Receiver<Input>,
    mut handler: Box<dyn AcpHandler>,
) {
    let _ = shared.reader.set(std::thread::current().id());
    let reason = loop {
        match input.recv() {
            Ok(Input::Line(line)) => {
                if let Some(msg) = parse_incoming(&line) {
                    route(shared, queue, handler.as_mut(), msg);
                } else {
                    tracing::debug!("acp: skipped a malformed line of {} bytes", line.len());
                }
            }
            Ok(Input::PromptUnsent(id, error)) => {
                if lock(&shared.state).pending.remove(&id).is_some() {
                    handler.prompt_finished(id, Err(error));
                }
            }
            Ok(Input::End(reason)) => break reason,
            Err(_) => break CloseReason::Eof,
        }
    };
    let mut unfinished = Vec::new();
    {
        let mut st = lock(&shared.state);
        st.closed = true;
        st.permissions.clear();
        st.elicitations.clear();
        for (id, pending) in st.pending.drain() {
            match pending {
                Pending::Blocking(tx, _) => {
                    let _ = tx.send(Err(AcpError::Closed));
                }
                Pending::Prompt => unfinished.push(id),
            }
        }
    }
    unfinished.sort_unstable();
    for id in unfinished {
        handler.prompt_finished(id, Err(AcpError::Closed));
    }
    tracing::debug!("acp: connection closed: {reason:?}");
    handler.closed(reason);
    // Last: this closes the agent's stdin once the writer gets to it.
    if let Some(queue) = queue.upgrade() {
        queue.close();
    }
}

/// Reads until the end of the input or until the reader thread is gone.
pub(super) fn run_pump<R: Read>(reader: R, input: &SyncSender<Input>, max_line: usize) {
    let mut reader = BufReader::new(reader);
    let reason = loop {
        let mut buf = Vec::new();
        let limit = u64::try_from(max_line)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        match (&mut reader).take(limit).read_until(b'\n', &mut buf) {
            Ok(0) => break CloseReason::Eof,
            Ok(_) => {}
            Err(e) => break CloseReason::Error(format!("read failed: {e}")),
        }
        let complete = buf.last() == Some(&b'\n');
        if complete {
            buf.pop();
        }
        if buf.len() > max_line {
            break CloseReason::Error(format!("line longer than {max_line} bytes"));
        }
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if input.send(Input::Line(buf)).is_err() {
            return;
        }
    };
    let _ = input.send(Input::End(reason));
}

fn route(shared: &Shared, queue: &Weak<Queue>, handler: &mut dyn AcpHandler, msg: Incoming) {
    match msg {
        Incoming::Response { id, outcome } => route_response(shared, handler, &id, outcome),
        Incoming::Request { id, method, params } => {
            route_request(shared, queue, handler, id, &method, params);
        }
        Incoming::Notification { method, params } => {
            route_notification(shared, handler, &method, &params);
        }
    }
}

fn route_response(
    shared: &Shared,
    handler: &mut dyn AcpHandler,
    id: &Value,
    outcome: Result<Value, (i64, String)>,
) {
    let pending = id
        .as_u64()
        .and_then(|id| lock(&shared.state).pending.remove(&id));
    let result = outcome.map_err(|(code, message)| AcpError::Rpc { code, message });
    match (pending, id.as_u64()) {
        (Some(Pending::Blocking(tx, on_reply)), _) => {
            if result.is_ok()
                && let Some(on_reply) = on_reply
            {
                on_reply();
            }
            let _ = tx.send(result);
        }
        (Some(Pending::Prompt), Some(id)) => {
            let stop = result.and_then(|v| {
                v.get("stopReason")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| AcpError::Protocol("prompt reply has no stopReason".into()))
            });
            handler.prompt_finished(id, stop);
        }
        _ => tracing::debug!("acp: ignored a response for an unknown request id"),
    }
}

fn route_request(
    shared: &Shared,
    queue: &Weak<Queue>,
    handler: &mut dyn AcpHandler,
    id: Value,
    method: &str,
    params: Value,
) {
    if method == "session/request_permission" {
        match serde_json::from_value::<PermissionRequest>(params) {
            Ok(req) => {
                let reply_id = id.clone();
                let key = id.to_string();
                lock(&shared.state).permissions.insert(key.clone());
                if !handler.permission_requested(id, req) {
                    // Removed first, so an answer already sent is not doubled.
                    let unanswered = lock(&shared.state).permissions.remove(&key);
                    if unanswered {
                        tracing::info!(
                            "acp: answered a permission request cancelled, no session could take it"
                        );
                        let outcome = PermissionOutcome::Cancelled.to_result();
                        reply(queue, &result_msg(&reply_id, outcome));
                    }
                }
            }
            Err(_) => reply(queue, &error_msg(&id, INVALID_PARAMS, "invalid params")),
        }
        return;
    }
    if method == "elicitation/create" {
        route_elicitation(shared, queue, handler, id, params);
        return;
    }
    tracing::debug!("acp: refused agent request {method}");
    reply(queue, &error_msg(&id, METHOD_NOT_FOUND, "method not found"));
}

fn route_elicitation(
    shared: &Shared,
    queue: &Weak<Queue>,
    handler: &mut dyn AcpHandler,
    id: Value,
    params: Value,
) {
    let Ok(mut req) = serde_json::from_value::<ElicitationRequest>(params) else {
        reply(queue, &error_msg(&id, INVALID_PARAMS, "invalid params"));
        return;
    };
    // The message, schema and answer are agent or user text: never logged.
    tracing::debug!(
        "acp: elicitation/create {id}, tool call id present: {}",
        req.tool_call_id.is_some()
    );
    let key = id.to_string();
    req.id = id;
    lock(&shared.state).elicitations.insert(key.clone());
    if !handler.elicitation_requested(&req) {
        // Removed first, so an answer already sent is not doubled.
        let unanswered = lock(&shared.state).elicitations.remove(&key);
        if unanswered {
            tracing::info!("acp: answered an elicitation cancel, no session could take it");
            let outcome = ElicitationOutcome::Cancel.to_result();
            reply(queue, &result_msg(&req.id, outcome));
        }
    }
}

fn route_notification(shared: &Shared, handler: &mut dyn AcpHandler, method: &str, params: &Value) {
    match method {
        "session/update" => {
            let session_id = params.get("sessionId").and_then(Value::as_str);
            let update = params.get("update");
            let tag = update
                .and_then(|u| u.get("sessionUpdate"))
                .and_then(Value::as_str);
            if let (Some(session_id), Some(update), Some(tag)) = (session_id, update, tag) {
                handler.session_update(session_id, tag, update);
            } else {
                tracing::debug!("acp: skipped a session/update without session or tag");
            }
        }
        "$/cancel_request" => {
            let id = params.get("id").or_else(|| params.get("requestId"));
            if let Some(id) = id {
                let key = id.to_string();
                // Each lock ends with its statement: none is held in a callback.
                let elicitation = lock(&shared.state).elicitations.remove(&key);
                if elicitation {
                    tracing::debug!("acp: the agent withdrew elicitation {id}");
                    handler.elicitation_cancelled(id);
                    return;
                }
                let permission = lock(&shared.state).permissions.remove(&key);
                if permission {
                    handler.permission_cancelled(id);
                }
            }
        }
        _ => tracing::debug!("acp: ignored notification {method}"),
    }
}

/// Queued and never waited for: this thread must not stop for a stuck write.
fn reply(queue: &Weak<Queue>, msg: &Value) {
    let sent = queue
        .upgrade()
        .ok_or(AcpError::Closed)
        .and_then(|q| q.push(msg, Kind::Plain(None)));
    if let Err(e) = sent {
        tracing::debug!("acp: could not answer an agent request: {e}");
    }
}
