//! `send_message`'s entry for both surfaces (#1111): a bare id, or one
//! qualified with this daemon's own id, is a local send; `<daemonId>/<id>`
//! goes to a linked daemon through `peer_mail`'s router. A bare id is never
//! looked up on a peer, and no error here carries peer-supplied text.

use std::sync::Arc;

use serde::Serialize;

use super::mail::{
    MailContext, SendMessageArgs, SendMessageOut, check_message, messages_sent_lately,
    rate_refusal, send_message,
};
use super::mail_routing::{ForeignRecipient, record_foreign_send};
use super::{VerbError, VerbResult, internal};
use crate::agent_api::auth::Caller;
use crate::agent_api::state::AgentApiState;
use crate::db::Database;
use crate::event_sink::SharedEventSink;
use crate::peer_ids::{Target, is_harness_id, is_room_id, qualify};
use crate::peer_mail::{MailRouter, NewSend, SendError, SendOutcome};
use crate::review::now_ms;
use skein_proto::rooms::Room;

/// What `send_message` answers. A local send and one to a linked daemon
/// have their own shapes; only the second has `state` and `daemon`.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum SendReply {
    Local(SendMessageOut),
    Foreign(ForeignSendOut),
}

/// Where a message to a linked daemon stands when the call returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SendState {
    Delivered,
    Queued,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedDaemon {
    pub id: String,
    /// The label this daemon stores for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_name: Option<String>,
}

/// The ids are qualified; the resolved ones and the names are there only
/// once delivered.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignSendOut {
    pub message_id: String,
    pub state: SendState,
    pub daemon: LinkedDaemon,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_room_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_harness_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_room_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_harness_name: Option<String>,
}

/// Send to wherever `args.to` points. Only a [`SendReply::Local`] changed a
/// mailbox of this daemon.
pub async fn send_message_routed(
    state: &AgentApiState,
    caller: &Caller,
    args: &SendMessageArgs,
    mail: &MailContext,
) -> VerbResult<SendReply> {
    let local = |to: String| {
        send_message(
            &state.db,
            caller,
            &SendMessageArgs {
                to,
                body: args.body.clone(),
            },
            mail.policy,
            mail.agent_sees_mcp,
            mail.events.as_deref(),
        )
        .map(SendReply::Local)
    };
    match Target::parse(args.to.trim(), &state.daemon_id) {
        Ok(Target::Local(to)) => local(to),
        Ok(Target::Foreign { daemon_id, id }) => {
            check_message(mail.policy, &args.body)?;
            send_foreign(state, caller, &args.body, mail, daemon_id, id)
                .await
                .map(SendReply::Foreign)
        }
        Err(code) => {
            check_message(mail.policy, &args.body)?;
            Err(VerbError::Refused(format!(
                "{code}: `to` is a room or harness id, or <daemonId>/<id> for one on a \
                 linked machine; nothing was sent or queued"
            )))
        }
    }
}

async fn send_foreign(
    state: &AgentApiState,
    caller: &Caller,
    body: &str,
    mail: &MailContext,
    daemon_id: String,
    id: String,
) -> VerbResult<ForeignSendOut> {
    let Some(peer_mail) = state.peer_mail() else {
        return Err(VerbError::Refused(
            "mail to linked machines is not available here; nothing was sent or queued".into(),
        ));
    };
    if !peer_mail
        .directory
        .is_linked(&daemon_id)
        .map_err(internal)?
    {
        return Err(VerbError::NotFound(format!(
            "unknown_daemon: no link to daemon {daemon_id}; nothing was sent or queued"
        )));
    }
    if !is_room_id(&caller.room_id)
        || caller
            .harness_id
            .as_deref()
            .is_some_and(|h| !is_harness_id(h))
    {
        return Err(VerbError::Refused(
            "invalid_id: the id of this room or harness has a form a linked machine does \
             not accept, so mail from here cannot be sent there; nothing was sent or queued"
                .into(),
        ));
    }
    // As for a local send, the check and the insert are not one step.
    let now = now_ms();
    let sent = messages_sent_lately(&state.db, &caller.room_id, now)?;
    if let Some(refusal) = rate_refusal(sent) {
        return Err(VerbError::Refused(format!(
            "rate_limited: {refusal}; nothing was sent or queued"
        )));
    }
    let host_name = peer_mail.directory.label(&daemon_id).map_err(internal)?;
    let rooms = state.db.all_rooms().map_err(internal)?;
    let from_room = rooms.iter().find(|r| r.id == caller.room_id);
    let from_harness_name = caller.harness_id.as_deref().and_then(|hid| {
        from_room
            .and_then(|r| r.harnesses.iter().find(|h| h.id == hid))
            .map(|h| format!("{} · {}", h.kind, h.name))
    });

    let job = ForeignJob {
        router: Arc::clone(&peer_mail.router),
        db: Arc::clone(&state.db),
        events: mail.events.clone(),
        send: NewSend {
            to_daemon_id: daemon_id,
            to_id: id,
            from_room_id: caller.room_id.clone(),
            from_harness_id: caller.harness_id.clone(),
            from_room_name: from_room.map(|r| r.name.clone()),
            from_harness_name,
            body: body.to_owned(),
        },
        caller: caller.clone(),
        rooms,
        host_name,
        now,
    };
    // Its own task: a caller that hangs up must not leave a message that was
    // sent or queued without its feed row.
    tokio::spawn(job.run())
        .await
        .map_err(|e| internal(e.to_string()))?
}

/// A checked send to a linked daemon, owning what it needs to finish.
struct ForeignJob {
    router: Arc<MailRouter>,
    db: Arc<Database>,
    events: Option<SharedEventSink>,
    send: NewSend,
    caller: Caller,
    rooms: Vec<Room>,
    host_name: Option<String>,
    now: i64,
}

impl ForeignJob {
    /// Sends, and records the sender's feed row unless the message was refused.
    async fn run(self) -> VerbResult<ForeignSendOut> {
        let Self {
            router,
            db,
            events,
            send,
            caller,
            rooms,
            host_name,
            now,
        } = self;
        let daemon_id = send.to_daemon_id.clone();
        let id = send.to_id.clone();
        let outcome = router.send(send).await.map_err(|e| match e {
            SendError::Db(e) => internal(e),
            SendError::Stopped => {
                VerbError::Refused("this Skein is stopping; nothing was sent or queued".to_owned())
            }
        })?;
        let (message_id, send_state, delivered) = match outcome {
            SendOutcome::Delivered {
                message_id,
                delivered,
            } => (message_id, SendState::Delivered, Some(delivered)),
            SendOutcome::Queued { message_id } => (message_id, SendState::Queued, None),
            SendOutcome::Refused { code, .. } => return Err(final_refusal(code)),
        };

        let to = qualify(&daemon_id, &id);
        let (to_room_id, to_harness_id, to_room_name, to_harness_name) = match delivered {
            Some(d) => (
                Some(qualify(&daemon_id, &d.room_id)),
                Some(qualify(&daemon_id, &d.harness_id)),
                d.room_name,
                d.harness_name,
            ),
            None => (None, None, None, None),
        };
        // Queued mail to a harness id has no known room.
        let feed_room_id = to_room_id
            .clone()
            .or_else(|| is_room_id(&id).then(|| to.clone()));
        let feed_room_name = format!(
            "{} @ {}",
            to_room_name.as_deref().unwrap_or(&id),
            host_name.as_deref().unwrap_or(&daemon_id)
        );
        record_foreign_send(
            &db,
            events.as_deref(),
            &rooms,
            &caller,
            &message_id,
            &ForeignRecipient {
                room_id: feed_room_id.as_deref(),
                room_name: &feed_room_name,
                harness_id: to_harness_id.as_deref(),
                harness_label: to_harness_name.as_deref(),
            },
            now,
        );

        Ok(ForeignSendOut {
            message_id,
            state: send_state,
            daemon: LinkedDaemon {
                id: daemon_id,
                host_name,
            },
            to,
            to_room_id,
            to_harness_id,
            to_room_name,
            to_harness_name,
        })
    }
}

/// A final refusal of the attempt the sender waited for, in our own words.
fn final_refusal(code: &str) -> VerbError {
    let words = match code {
        "not_found" => "the linked machine has no room or harness with that id",
        "archived" => "the recipient's room is archived",
        "cannot_read_mail" => "nothing at that address can read mail",
        "mail_disabled" => "the Mail tools are turned off on the linked machine",
        "duplicate_id" => "the linked machine already holds another message with this id",
        "invalid_id" => "the linked machine does not accept one of the ids in this message",
        "invalid_body" => "the linked machine does not accept this message body",
        "peer_scope" => "the linked machine does not allow this machine to send it mail",
        _ => "the linked machine refused it",
    };
    let message = format!("{code}: {words}; it was not delivered and is not queued");
    if code == "not_found" {
        VerbError::NotFound(message)
    } else {
        VerbError::Refused(message)
    }
}
