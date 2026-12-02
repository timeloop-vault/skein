//! Hermes profile requests: list the profiles, preview the edit to one,
//! and make it.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HermesProfileRequest {
    /// `hermes_list_profiles`.
    ListProfiles,
    /// `hermes_profile_entry_preview`.
    EntryPreview { profile: String },
    /// `hermes_profile_inject`.
    Inject { profile: String },
}

impl HermesProfileRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListProfiles => "listProfiles",
            Self::EntryPreview { .. } => "entryPreview",
            Self::Inject { .. } => "inject",
        }
    }
}
