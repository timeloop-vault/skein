//! The global manual todo list (#335): boot-time load and wholesale save.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TodosRequest {
    /// `db_load_global_todos`.
    Load,
    /// `db_save_global_todos`; the todos are the frontend's opaque JSON.
    Save { todos: Vec<serde_json::Value> },
}

impl TodosRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Save { .. } => "save",
        }
    }
}
