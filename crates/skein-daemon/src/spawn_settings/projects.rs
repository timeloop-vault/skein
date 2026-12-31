//! Per-project settings, and which project a room belongs to.

use serde::{Deserialize, Serialize};
use skein_proto::rooms::Room;

use super::SpawnSettings;

/// What one project overrides. `None` = use the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectSettings {
    /// Whether a review sign-off is required.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signoff_required: Option<bool>,
    /// Display only: the folder name when the choice was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The `SpawnSettings::projects` keys of a room's project: one per root commit
/// of its repo, so clones, forks and worktrees share them; without any, its
/// folder's path (main checkout, else folder). Empty = no project. A rule on
/// the record alone, no disk access. Nothing else computes keys, except the
/// Settings page's copy (`app/src/spawnEnv/signoffSettings.ts`).
#[must_use]
pub fn project_keys(room: &Room) -> Vec<String> {
    let roots = room.repo_identity.iter().flat_map(|i| &i.root_commits);
    let keys: Vec<String> = roots.map(|sha| format!("root:{sha}")).collect();
    if !keys.is_empty() {
        return keys;
    }
    path_key(room).into_iter().collect()
}

/// The folder's key: main checkout, else folder.
fn path_key(room: &Room) -> Option<String> {
    [&room.repo_root, &room.cwd]
        .into_iter()
        .flatten()
        .find(|path| !path.is_empty())
        .map(|path| format!("path:{path}"))
}

/// Whether `room` requires a sign-off: its project's override, else the
/// default. Where its keys disagree, required wins. An On stored for the
/// folder also counts once the room has root keys; an Off does not, as
/// another repo may sit at that path later.
#[must_use]
pub fn signoff_required(settings: &SpawnSettings, room: &Room) -> bool {
    let value = |key: &String| settings.projects.get(key)?.signoff_required;
    let folder_on = path_key(room).as_ref().and_then(value).filter(|&on| on);
    project_keys(room)
        .iter()
        .filter_map(value)
        .chain(folder_on)
        .reduce(|a, b| a || b)
        .unwrap_or(settings.signoff_required)
}

/// Which of the keys an older client does not know were in a saved object.
#[derive(Debug, Clone, Copy)]
pub struct SentKeys {
    signoff_required: bool,
    projects: bool,
}

impl SentKeys {
    #[must_use]
    pub fn of(raw: &serde_json::Value) -> Self {
        Self {
            signoff_required: raw.get("signoffRequired").is_some(),
            projects: raw.get("projects").is_some(),
        }
    }

    /// Put the stored value back for every key the save did not send.
    pub fn keep_unsent(self, settings: &mut SpawnSettings, stored: &SpawnSettings) {
        if !self.signoff_required {
            settings.signoff_required = stored.signoff_required;
        }
        if !self.projects {
            settings.projects.clone_from(&stored.projects);
        }
    }
}

#[cfg(test)]
mod tests;
