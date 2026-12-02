//! Prompt-delivery requests: a manual send, the read-only gate check,
//! "deliver held mail now", the client-only facts and the held-mail snapshot.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DeliveryRequest {
    /// `harness_send_prompt`.
    SendPrompt { harness_id: String, body: String },
    /// `harness_gate_check`; `mode` is the daemon's `GateMode`.
    GateCheck {
        harness_id: String,
        body: Option<String>,
        mode: serde_json::Value,
    },
    /// `mail_deliver_now`.
    MailDeliverNow { harness_id: String },
    /// `harness_client_facts`; `draft` is the client's composer report
    /// (`{held, reason?}`).
    ClientFacts {
        harness_id: String,
        draft: serde_json::Value,
        user_input_seq: u64,
        report: u64,
    },
    /// `mail_held_snapshot`.
    MailHeldSnapshot,
}

impl DeliveryRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::SendPrompt { .. } => "sendPrompt",
            Self::GateCheck { .. } => "gateCheck",
            Self::MailDeliverNow { .. } => "mailDeliverNow",
            Self::ClientFacts { .. } => "clientFacts",
            Self::MailHeldSnapshot => "mailHeldSnapshot",
        }
    }
}
