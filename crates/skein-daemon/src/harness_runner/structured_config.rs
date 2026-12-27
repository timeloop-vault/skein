//! Changing a session option of a running structured session (#947): the
//! request goes to the adapter, and its confirmation (the reply is the only
//! one; `model` sends no notification) is published into the harness's update
//! stream like any other update, so every attached view and the replay log get
//! it. A confirmed pick of a saved option is also written to the record
//! (#963, `structured_options.rs`).
//!
//! Picks on one harness run one at a time, so the record and the views end on
//! the same value.

use std::sync::Arc;

use skein_proto::harness_update::{ConfigOption, HarnessUpdate};

use super::HarnessRunner;
use super::structured_options::{note_confirmed, save_change};
use super::structured_seam::StructuredHandle;
use crate::acp::AcpError;
use crate::structured::agent_gone::is_agent_gone;

/// The option the harness record owns, not the session.
pub const OWNED_OPTION: &str = "agent";

/// Why a change was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetConfigError {
    /// The harness record owns this option.
    Owned,
    /// No session for the harness.
    NoSession,
    /// The adapter refused it; its own message.
    Rejected(String),
    /// The connection failed.
    Failed(String),
}

impl HarnessRunner {
    /// Set one option of the harness's session and publish the adapter's
    /// updated list when the reply carries one.
    ///
    /// # Errors
    /// [`SetConfigError`]; `agent` is refused before anything is sent.
    pub fn structured_set_config_option(
        &self,
        harness_id: &str,
        config_id: &str,
        value: &str,
    ) -> Result<(), SetConfigError> {
        if config_id == OWNED_OPTION {
            return Err(SetConfigError::Owned);
        }
        // The entries lock is released before the pick lock is waited for.
        let (handle, pick) = self
            .structured
            .entries
            .lock()
            .get(harness_id)
            .map(|r| (Arc::clone(&r.handle), Arc::clone(&r.pick)))
            .ok_or(SetConfigError::NoSession)?;
        let _pick = pick.lock();
        let reply = handle.set_config_option(config_id, value);
        // The call blocked on the adapter: a restart or an end may have
        // replaced the session meanwhile, and its reply is then stale.
        let same = self
            .structured
            .handle_of(harness_id)
            .is_some_and(|c| Arc::ptr_eq(&c, &handle) && handle.is_live());
        if reply.is_ok() && !same {
            return Err(SetConfigError::NoSession);
        }
        match reply {
            Ok(Some(config_options)) if !config_options.is_empty() => {
                self.remember_pick(harness_id, config_id, &config_options, &handle);
                self.structured.stream().publish(
                    harness_id,
                    HarnessUpdate::ConfigOptionUpdate { config_options },
                );
                Ok(())
            }
            Ok(_) => {
                tracing::warn!(
                    harness_id,
                    config_id,
                    "adapter confirmed a session option change without an option list"
                );
                Ok(())
            }
            // The session ended on this answer, so there is none to speak of.
            Err(e) if is_agent_gone(&e) => Err(SetConfigError::NoSession),
            Err(AcpError::Rpc { message, .. }) => Err(SetConfigError::Rejected(message)),
            Err(other) => {
                // No answer: what the session runs on for this id is unknown.
                if same {
                    self.forget_confirmed(harness_id, config_id, &handle);
                }
                Err(SetConfigError::Failed(other.to_string()))
            }
        }
    }

    /// Stop laying a confirmed value of `config_id` over the adapter's updates
    /// (#963), while `handle` is still the harness's session.
    fn forget_confirmed(
        &self,
        harness_id: &str,
        config_id: &str,
        handle: &Arc<dyn StructuredHandle>,
    ) {
        let hooks = self
            .structured
            .entries
            .lock()
            .get(harness_id)
            .filter(|r| Arc::ptr_eq(&r.handle, handle))
            .map(|r| Arc::clone(&r.hooks));
        if let Some(hooks) = hooks {
            hooks.confirmed.lock().remove(config_id);
        }
    }

    /// Keep the adapter's confirmation of a pick for the session and save it
    /// on the record (#963), while `handle` is still the harness's session.
    fn remember_pick(
        &self,
        harness_id: &str,
        config_id: &str,
        reply: &[ConfigOption],
        handle: &Arc<dyn StructuredHandle>,
    ) {
        // The entry's lock is released before the store call.
        let found = self
            .structured
            .entries
            .lock()
            .get(harness_id)
            .filter(|r| Arc::ptr_eq(&r.handle, handle))
            .map(|r| {
                let change = save_change(reply, config_id, &r.start_defaults);
                (r.room_id.clone(), change, Arc::clone(&r.hooks))
            });
        let Some((room_id, change, hooks)) = found else {
            return;
        };
        note_confirmed(&mut hooks.confirmed.lock(), reply, config_id);
        if let Some(change) = change {
            self.save_session_option(&room_id, harness_id, config_id, change);
        }
    }
}
