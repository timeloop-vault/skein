//! The OS keychain, where device tokens live and nowhere else.

#[cfg(test)]
use std::collections::HashMap;
use std::fmt;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
use parking_lot::Mutex;

/// Why a keychain call failed. Display never contains a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeychainError {
    /// No usable keychain: no secret service, locked, or access denied. The
    /// caller says so and never falls back to a file.
    Unavailable(String),
    Failed(String),
}

impl fmt::Display for KeychainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "the OS keychain is not available: {m}"),
            Self::Failed(m) => write!(f, "the OS keychain failed: {m}"),
        }
    }
}

impl std::error::Error for KeychainError {}

/// Device tokens by daemon id.
pub(crate) trait TokenStore: Send + Sync {
    fn get(&self, daemon_id: &str) -> Result<Option<String>, KeychainError>;
    fn set(&self, daemon_id: &str, token: &str) -> Result<(), KeychainError>;
    /// Deleting a missing entry is `Ok`.
    fn delete(&self, daemon_id: &str) -> Result<(), KeychainError>;
    /// Proves the keychain works BEFORE a pairing code is spent: writes, reads
    /// back and deletes a throwaway entry.
    fn probe(&self) -> Result<(), KeychainError>;
}

const PROBE_VALUE: &str = "skein-keychain-probe";

fn probe_user() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("skein-probe-{}-{nanos}", std::process::id())
}

/// The real thing: Credential Manager, Keychain or Secret Service through the
/// `keyring` crate. `service` is the bundle identifier, so the dev, local and
/// release profiles keep apart; the account is the daemon id.
pub(crate) struct OsKeychain {
    service: String,
}

impl OsKeychain {
    pub(crate) fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    #[cfg(not(windows))]
    fn entry(&self, user: &str) -> Result<keyring::Entry, KeychainError> {
        keyring::Entry::new(&self.service, user).map_err(map_error)
    }

    /// Windows: the same target name as `keyring::Entry::new` (persistence is
    /// not part of it), written with local-machine persistence so the token
    /// does not roam with a domain profile. `store_status` initialises the
    /// default store that `keyring_core::Entry` needs.
    #[cfg(windows)]
    fn entry(&self, user: &str) -> Result<keyring_core::Entry, KeychainError> {
        if keyring::Entry::store_status().is_err() {
            return Err(map_error(keyring::Error::NoDefaultStore));
        }
        keyring_core::Entry::new_with_modifiers(
            &self.service,
            user,
            &std::collections::HashMap::from([("persistence", "Local")]),
        )
        .map_err(map_error)
    }
}

fn map_error(e: keyring::Error) -> KeychainError {
    use keyring::Error;
    match e {
        Error::NoStorageAccess(_) | Error::PlatformFailure(_) | Error::NoDefaultStore => {
            KeychainError::Unavailable(e.to_string())
        }
        other => KeychainError::Failed(other.to_string()),
    }
}

impl TokenStore for OsKeychain {
    fn get(&self, daemon_id: &str) -> Result<Option<String>, KeychainError> {
        match self.entry(daemon_id)?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_error(e)),
        }
    }

    fn set(&self, daemon_id: &str, token: &str) -> Result<(), KeychainError> {
        self.entry(daemon_id)?
            .set_password(token)
            .map_err(map_error)
    }

    fn delete(&self, daemon_id: &str) -> Result<(), KeychainError> {
        match self.entry(daemon_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_error(e)),
        }
    }

    fn probe(&self) -> Result<(), KeychainError> {
        let user = probe_user();
        self.set(&user, PROBE_VALUE)?;
        let read = self.get(&user);
        let deleted = self.delete(&user);
        match read? {
            Some(v) if v == PROBE_VALUE => deleted,
            _ => Err(KeychainError::Failed(
                "a test entry did not read back".to_string(),
            )),
        }
    }
}

/// In memory, for tests of the code that takes a `TokenStore`.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct MemoryTokenStore {
    tokens: Mutex<HashMap<String, String>>,
    unavailable: AtomicBool,
    fail_writes: AtomicBool,
}

#[cfg(test)]
impl MemoryTokenStore {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Makes every call report `Unavailable` (or stops doing so).
    pub(crate) fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    /// Makes `set` fail while the probe's own write (and everything else)
    /// still works.
    pub(crate) fn set_failing_writes(&self, failing: bool) {
        self.fail_writes.store(failing, Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), KeychainError> {
        if self.unavailable.load(Ordering::SeqCst) {
            Err(KeychainError::Unavailable("test keychain".to_string()))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
impl TokenStore for MemoryTokenStore {
    fn get(&self, daemon_id: &str) -> Result<Option<String>, KeychainError> {
        self.check()?;
        Ok(self.tokens.lock().get(daemon_id).cloned())
    }

    fn set(&self, daemon_id: &str, token: &str) -> Result<(), KeychainError> {
        self.check()?;
        if self.fail_writes.load(Ordering::SeqCst) && !daemon_id.starts_with("skein-probe-") {
            return Err(KeychainError::Failed("test write failure".to_string()));
        }
        self.tokens
            .lock()
            .insert(daemon_id.to_string(), token.to_string());
        Ok(())
    }

    fn delete(&self, daemon_id: &str) -> Result<(), KeychainError> {
        self.check()?;
        self.tokens.lock().remove(daemon_id);
        Ok(())
    }

    fn probe(&self) -> Result<(), KeychainError> {
        self.check()?;
        let user = probe_user();
        self.set(&user, PROBE_VALUE)?;
        let ok = self.get(&user)?.as_deref() == Some(PROBE_VALUE);
        self.delete(&user)?;
        if ok {
            Ok(())
        } else {
            Err(KeychainError::Failed(
                "a test entry did not read back".to_string(),
            ))
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::{OsKeychain, TokenStore};

    /// Removes the throwaway entry even when an assertion fails.
    struct Cleanup<'a>(&'a OsKeychain, &'a str);

    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = self.0.delete(self.1);
        }
    }

    /// Real Credential Manager; writes only a throwaway entry.
    #[test]
    #[ignore = "writes to the real Windows Credential Manager"]
    fn credential_manager_uses_local_persistence() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let service = format!(
            "com.timeloop-vault.skein.test987-{}-{nanos}",
            std::process::id()
        );
        let keychain = OsKeychain::new(service);
        let daemon = "daemon-test987";
        let _cleanup = Cleanup(&keychain, daemon);

        keychain.probe().expect("probe");
        keychain.set(daemon, "tok-test987").expect("set");
        assert_eq!(
            keychain.get(daemon).expect("get").as_deref(),
            Some("tok-test987")
        );
        let attrs = keychain
            .entry(daemon)
            .expect("entry")
            .get_attributes()
            .expect("attributes");
        assert_eq!(attrs.get("persistence").map(String::as_str), Some("Local"));

        keychain.delete(daemon).expect("delete");
        assert_eq!(keychain.get(daemon).expect("get after delete"), None);
        keychain.delete(daemon).expect("second delete");
    }
}
