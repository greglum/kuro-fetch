//! The one Keychain record each hosted connector keeps: tokens or API key, the client
//! registration, endpoints, and non-secret choices such as the Notion database. Saved as a single
//! item so a rotated refresh token and its access token are written together.

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::RuntimeError;
use crate::remote_discovery::Trust;
use crate::remote_http::{Http, origin};
use crate::remote_loopback::Loopback;
use crate::remote_oauth::{AuthServer, Client};
use crate::remote_presets::RemoteService;
use crate::secret_vault::SecretVault;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteConnectionState {
    NotConnected,
    Connected,
    NeedsReconnect,
}

/// What the UI may know about a hosted connector. Never carries a credential.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectorStatus {
    pub service: String,
    pub connector_id: String,
    pub state: RemoteConnectionState,
    pub uses_api_key: bool,
    pub account_label: Option<String>,
    pub notion_database_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDatabaseOption {
    pub url: String,
    pub title: String,
}

/// What happened at the service when the user disconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteRevokeOutcome {
    /// The service confirmed it revoked access.
    Revoked,
    /// Nothing was signed in, so there was nothing to revoke.
    NotNeeded,
    /// The service offers no way to revoke this credential (for example a Linear API key).
    NotSupported,
    /// The revoke request failed; the user should remove access in the service's settings.
    Failed,
}

/// Disconnect always removes the sign-in from this Mac; `revoke` says what the service did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDisconnectResult {
    pub status: RemoteConnectorStatus,
    pub revoke: RemoteRevokeOutcome,
}

/// No `Debug`: this holds credentials.
#[derive(Serialize, Deserialize, Default)]
pub(crate) struct Stored {
    #[serde(default)]
    pub(crate) api_key: bool,
    #[serde(default)]
    pub(crate) access_token: String,
    pub(crate) refresh_token: Option<String>,
    pub(crate) expires_at: Option<i64>,
    pub(crate) client_id: Option<String>,
    pub(crate) client_secret: Option<String>,
    pub(crate) client_auth: Option<String>,
    pub(crate) issuer: Option<String>,
    pub(crate) token_endpoint: Option<String>,
    pub(crate) revocation_endpoint: Option<String>,
    pub(crate) resource: Option<String>,
    pub(crate) redirect_uri: Option<String>,
    #[serde(default)]
    pub(crate) needs_reconnect: bool,
    pub(crate) account_label: Option<String>,
    pub(crate) notion_database_url: Option<String>,
    pub(crate) notion_database_title: Option<String>,
}

impl Stored {
    pub(crate) fn client(&self) -> Option<Client> {
        Some(Client {
            client_id: self.client_id.clone()?,
            client_secret: self.client_secret.clone(),
            auth_method: self.client_auth.clone().unwrap_or_else(|| "none".into()),
        })
    }

    pub(crate) fn set_client(&mut self, server: &AuthServer, client: &Client, redirect_uri: &str) {
        self.client_id = Some(client.client_id.clone());
        self.client_secret = client.client_secret.clone();
        self.client_auth = Some(client.auth_method.clone());
        self.issuer = Some(server.issuer.clone());
        self.token_endpoint = Some(server.token_endpoint.clone());
        self.revocation_endpoint = server.revocation_endpoint.clone();
        self.resource = Some(server.resource.clone());
        self.redirect_uri = Some(redirect_uri.to_string());
    }

    /// Credential values the scrubbers must remove from any server text.
    pub(crate) fn secrets(&self) -> Vec<String> {
        [
            Some(&self.access_token),
            self.refresh_token.as_ref(),
            self.client_secret.as_ref(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect()
    }

    pub(crate) fn clear_tokens(&mut self) {
        self.access_token.clear();
        self.refresh_token = None;
        self.expires_at = None;
    }

    pub(crate) fn state(&self) -> RemoteConnectionState {
        if self.needs_reconnect {
            RemoteConnectionState::NeedsReconnect
        } else if self.access_token.is_empty() {
            RemoteConnectionState::NotConnected
        } else {
            RemoteConnectionState::Connected
        }
    }
}

pub(crate) fn status_of(service: RemoteService, stored: Option<&Stored>) -> RemoteConnectorStatus {
    let state = stored.map_or(RemoteConnectionState::NotConnected, Stored::state);
    let connected = state != RemoteConnectionState::NotConnected;
    RemoteConnectorStatus {
        service: service.key().to_string(),
        connector_id: service.connector_id().to_string(),
        state,
        uses_api_key: connected && stored.is_some_and(|s| s.api_key),
        account_label: stored
            .filter(|_| connected)
            .and_then(|s| s.account_label.clone()),
        notion_database_title: stored
            .filter(|_| connected)
            .and_then(|s| s.notion_database_title.clone()),
    }
}

pub(crate) struct PendingSignIn {
    pub(crate) service: RemoteService,
    pub(crate) loopback: Loopback,
    pub(crate) verifier: String,
    pub(crate) state: String,
    pub(crate) server: AuthServer,
    /// A new registration stays here, unsaved, until it is saved together with its own grant.
    pub(crate) client: Client,
    /// The sign-in generation this attempt belongs to; a later cancel or disconnect bumps it.
    pub(crate) generation: u64,
}

/// Held while reading, refreshing, or rewriting a connector's Keychain record: the in-process
/// mutex plus an advisory file lock, so a second app instance sharing the same Keychain item
/// never replays a rotated refresh token.
pub(crate) struct Exclusive<'a> {
    _local: MutexGuard<'a, ()>,
    _file: Option<File>,
}

pub(crate) struct RemoteState {
    vault: Mutex<Option<Arc<dyn SecretVault>>>,
    /// Serializes token use and refresh, so a rotated refresh token is never replayed.
    pub(crate) session: Mutex<()>,
    pub(crate) pending: Mutex<Option<PendingSignIn>>,
    generation: AtomicU64,
    lock_path: Option<PathBuf>,
    endpoints: Mutex<HashMap<RemoteService, String>>,
    pub(crate) http: Http,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RemoteState {
    /// `lock_path` sits next to the database, so test databases never share a lock with the app.
    pub(crate) fn new(lock_path: Option<PathBuf>) -> Self {
        Self {
            vault: Mutex::new(None),
            session: Mutex::new(()),
            pending: Mutex::new(None),
            generation: AtomicU64::new(0),
            lock_path,
            endpoints: Mutex::new(HashMap::new()),
            http: Http::new(),
        }
    }

    pub(crate) fn exclusive(&self) -> Result<Exclusive<'_>, RuntimeError> {
        let local = lock(&self.session);
        let file = match &self.lock_path {
            Some(path) => {
                let file = File::options()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(path)
                    .and_then(|f| f.lock().map(|()| f))
                    .map_err(|_| RuntimeError::Io("Could not lock the saved sign-in.".into()))?;
                Some(file)
            }
            None => None,
        };
        Ok(Exclusive {
            _local: local,
            _file: file,
        })
    }

    /// Starts a new sign-in generation; any sign-in from an earlier one must not be saved.
    pub(crate) fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub(crate) fn set_vault(&self, vault: Arc<dyn SecretVault>) {
        *lock(&self.vault) = Some(vault);
    }

    #[cfg(test)]
    pub(crate) fn set_endpoint(&self, service: RemoteService, url: String) {
        lock(&self.endpoints).insert(service, url);
    }

    /// The MCP URL and the origins its sign-in may use. A test override trusts only its own origin.
    pub(crate) fn trust(&self, service: RemoteService) -> Trust {
        match lock(&self.endpoints).get(&service) {
            Some(url) => Trust::new(url.clone(), origin(url).into_iter().collect()),
            None => Trust::new(
                service.mcp_url().to_string(),
                service
                    .allowed_origins()
                    .iter()
                    .map(|o| (*o).to_string())
                    .collect(),
            ),
        }
    }

    pub(crate) fn url(&self, service: RemoteService) -> String {
        lock(&self.endpoints)
            .get(&service)
            .cloned()
            .unwrap_or_else(|| service.mcp_url().to_string())
    }

    fn vault(&self) -> Result<Arc<dyn SecretVault>, RuntimeError> {
        lock(&self.vault).clone().ok_or_else(|| {
            RuntimeError::Validation(
                "Connected services need the Keychain, which is not available here.".into(),
            )
        })
    }

    /// A record that fails to parse is treated as absent rather than shown to anyone.
    pub(crate) fn load(&self, service: RemoteService) -> Result<Option<Stored>, RuntimeError> {
        Ok(self
            .vault()?
            .read(service.vault_account())
            .and_then(|raw| serde_json::from_str(&raw).ok()))
    }

    pub(crate) fn save(&self, service: RemoteService, stored: &Stored) -> Result<(), RuntimeError> {
        let raw = serde_json::to_string(stored)
            .map_err(|_| RuntimeError::Io("Could not save the sign-in.".into()))?;
        if self.vault()?.write(service.vault_account(), &raw) {
            Ok(())
        } else {
            Err(RuntimeError::Io(
                "Could not save the sign-in to the Keychain.".into(),
            ))
        }
    }

    pub(crate) fn delete(&self, service: RemoteService) -> Result<(), RuntimeError> {
        if self.vault()?.delete(service.vault_account()) {
            Ok(())
        } else {
            Err(RuntimeError::Io(
                "Could not remove the saved sign-in from the Keychain.".into(),
            ))
        }
    }
}
