//! FFI types for hosted connectors and the foreign Keychain vault the app supplies.

use std::sync::Arc;

use kuro_fetch_runtime::{
    RemoteConnectionState, RemoteConnectorStatus, RemoteDatabaseOption, RemoteDisconnectResult,
    RemoteRevokeOutcome, SecretVault,
};

/// Implemented in Swift over the macOS Keychain. Rust stores connector credentials only here.
#[uniffi::export(with_foreign)]
pub trait FfiSecretVault: Send + Sync {
    fn read(&self, account: String) -> Option<String>;
    fn write(&self, account: String, value: String) -> bool;
    fn delete(&self, account: String) -> bool;
}

pub(crate) struct VaultBridge(pub(crate) Arc<dyn FfiSecretVault>);

impl SecretVault for VaultBridge {
    fn read(&self, account: &str) -> Option<String> {
        self.0.read(account.to_string())
    }

    fn write(&self, account: &str, value: &str) -> bool {
        self.0.write(account.to_string(), value.to_string())
    }

    fn delete(&self, account: &str) -> bool {
        self.0.delete(account.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRemoteConnectionState {
    NotConnected,
    Connected,
    NeedsReconnect,
}

impl From<RemoteConnectionState> for FfiRemoteConnectionState {
    fn from(s: RemoteConnectionState) -> Self {
        match s {
            RemoteConnectionState::NotConnected => Self::NotConnected,
            RemoteConnectionState::Connected => Self::Connected,
            RemoteConnectionState::NeedsReconnect => Self::NeedsReconnect,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRemoteConnectorStatus {
    pub service: String,
    pub connector_id: String,
    pub state: FfiRemoteConnectionState,
    pub uses_api_key: bool,
    pub account_label: Option<String>,
    pub notion_database_title: Option<String>,
}

impl From<RemoteConnectorStatus> for FfiRemoteConnectorStatus {
    fn from(s: RemoteConnectorStatus) -> Self {
        Self {
            service: s.service,
            connector_id: s.connector_id,
            state: s.state.into(),
            uses_api_key: s.uses_api_key,
            account_label: s.account_label,
            notion_database_title: s.notion_database_title,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRemoteDatabaseOption {
    pub url: String,
    pub title: String,
}

impl From<RemoteDatabaseOption> for FfiRemoteDatabaseOption {
    fn from(o: RemoteDatabaseOption) -> Self {
        Self {
            url: o.url,
            title: o.title,
        }
    }
}

/// What the service did on disconnect. The sign-in is always removed from this Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRemoteRevokeOutcome {
    Revoked,
    NotNeeded,
    NotSupported,
    Failed,
}

impl From<RemoteRevokeOutcome> for FfiRemoteRevokeOutcome {
    fn from(o: RemoteRevokeOutcome) -> Self {
        match o {
            RemoteRevokeOutcome::Revoked => Self::Revoked,
            RemoteRevokeOutcome::NotNeeded => Self::NotNeeded,
            RemoteRevokeOutcome::NotSupported => Self::NotSupported,
            RemoteRevokeOutcome::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRemoteDisconnectResult {
    pub status: FfiRemoteConnectorStatus,
    pub revoke: FfiRemoteRevokeOutcome,
}

impl From<RemoteDisconnectResult> for FfiRemoteDisconnectResult {
    fn from(r: RemoteDisconnectResult) -> Self {
        Self {
            status: r.status.into(),
            revoke: r.revoke.into(),
        }
    }
}
