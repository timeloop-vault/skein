//! The Hermes profile group (#794): what the app's `hermes_profile/commands.rs`
//! did. Each command reads or writes profile files, so it runs on the
//! blocking pool.

use skein_proto::Response;
use skein_proto::request::HermesProfileRequest;

use super::{Dispatcher, blocking, json, spawn_guarded};
use crate::hermes_profile::entries::{
    hook_inputs, inject_in, list_profiles_in, preview_in, root_or_err,
};
use crate::hermes_profile::hooks::HookInputs;

pub(super) async fn dispatch(d: &Dispatcher, request: HermesProfileRequest) -> Response {
    let settings = d.spawn_env.snapshot();
    let config = d.harness_config.clone();
    match request {
        HermesProfileRequest::ListProfiles => {
            let listing = spawn_guarded(move || {
                let root = crate::hermes_profile::effective_root(&settings);
                let inputs = if root.is_some() {
                    hook_inputs(&settings, &config)
                } else {
                    HookInputs::default()
                };
                list_profiles_in(root.as_deref(), &inputs)
            })?
            .await
            .map_err(|e| e.to_string())?;
            json(&listing)
        }
        HermesProfileRequest::EntryPreview { profile } => json(
            &blocking(move || {
                let root = root_or_err(&settings)?;
                preview_in(&root, &profile, &hook_inputs(&settings, &config))
            })
            .await?,
        ),
        HermesProfileRequest::Inject { profile } => json(
            &blocking(move || {
                let root = root_or_err(&settings)?;
                inject_in(&root, &profile, &hook_inputs(&settings, &config))
            })
            .await?,
        ),
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &HermesProfileRequest) -> bool {
    match request {
        HermesProfileRequest::ListProfiles
        | HermesProfileRequest::EntryPreview { .. }
        | HermesProfileRequest::Inject { .. } => true,
    }
}
