//! Accept requests (#1208): the setting that lets this daemon take
//! connections over the network. Local only: every other origin is refused
//! `local_only`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AcceptRequest {
    /// The setting and where the listener stands, as an `AcceptStatus`.
    Status,
    /// Changes the setting and answers the `AcceptStatus` after applying it.
    /// An absent field is unchanged; an empty `workspace_root` clears it.
    /// Refusals: `address_required`, `invalid_address`, `invalid_port`,
    /// `invalid_workspace_root: <why>`, `set_by_start_command`,
    /// `data_dir_not_private`, `save_failed: <why>`, `superseded` (a later
    /// `set` was applied while this one waited).
    Set {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_root: Option<String>,
    },
    /// This computer's addresses and this daemon's program, as an
    /// `AcceptLocalInfo`.
    LocalInfo,
}

impl AcceptRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Set { .. } => "set",
            Self::LocalInfo => "localInfo",
        }
    }
}
