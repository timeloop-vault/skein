//! Changing a session option of a running structured session (#947): the
//! request goes to the adapter, and its confirmation (the reply is the only
//! one; `model` sends no notification) is published into the harness's update
//! stream like any other update, so every attached view and the replay log get
//! it.

use std::sync::Arc;

use skein_proto::harness_update::HarnessUpdate;

use super::HarnessRunner;
use crate::acp::AcpError;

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
        let handle = self
            .structured
            .handle_of(harness_id)
            .ok_or(SetConfigError::NoSession)?;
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
            Err(AcpError::Rpc { message, .. }) => Err(SetConfigError::Rejected(message)),
            Err(other) => Err(SetConfigError::Failed(other.to_string())),
        }
    }
}
