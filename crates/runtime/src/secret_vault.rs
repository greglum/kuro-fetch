//! Where hosted-connector credentials live. The macOS app supplies a Keychain-backed vault over
//! FFI; Rust never writes credentials to SQLite, logs, or files.

use std::collections::HashMap;
use std::sync::Mutex;

/// One opaque value per account name. Implementations must store values only in the platform
/// credential store (the macOS Keychain in the app).
pub trait SecretVault: Send + Sync {
    fn read(&self, account: &str) -> Option<String>;
    /// Returns false when the value could not be saved.
    fn write(&self, account: &str, value: &str) -> bool;
    /// Returns false when an existing value could not be removed.
    fn delete(&self, account: &str) -> bool;
}

/// In-process vault for tests and fixture runs. Holds values in memory only.
#[derive(Default)]
pub struct MemoryVault {
    items: Mutex<HashMap<String, String>>,
}

impl MemoryVault {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every stored value, for tests that check where credentials ended up.
    pub fn values(&self) -> Vec<String> {
        self.items
            .lock()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default()
    }
}

impl SecretVault for MemoryVault {
    fn read(&self, account: &str) -> Option<String> {
        self.items.lock().ok()?.get(account).cloned()
    }

    fn write(&self, account: &str, value: &str) -> bool {
        self.items
            .lock()
            .map(|mut m| {
                m.insert(account.to_string(), value.to_string());
            })
            .is_ok()
    }

    fn delete(&self, account: &str) -> bool {
        self.items
            .lock()
            .map(|mut m| {
                m.remove(account);
            })
            .is_ok()
    }
}
