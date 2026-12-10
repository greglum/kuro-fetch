//! Hosted Notion and Linear connectors: browser sign-in (OAuth 2.1 + PKCE with a loopback
//! redirect), Linear API keys, disconnect with revocation, Notion database choice, and preset
//! pulls into import drafts. Credentials live only in the vault the app provides (Keychain).

use std::sync::Arc;

use serde_json::{Value, json};

use crate::connector_runtime::McpPullResult;
use crate::connector_runtime::extract::one_line;
use crate::remote_discovery::discover;
use crate::remote_loopback::{Expect, Loopback};
use crate::remote_mcp::{McpFail, RemoteMcp, result_json, unreadable};
use crate::remote_notion as notion;
use crate::remote_oauth::{
    AuthServer, Client, TokenFail, Tokens, authorize_url, exchange_code, pkce_challenge,
    random_token, register, revoke,
};
use crate::remote_presets::{LINEAR_LIST_ISSUES, RemoteService, linear_arguments, map_linear};
use crate::remote_store::{PendingSignIn, Stored, lock, status_of};
pub use crate::remote_store::{
    RemoteConnectionState, RemoteConnectorStatus, RemoteDatabaseOption, RemoteDisconnectResult,
    RemoteRevokeOutcome,
};
use crate::secret_vault::SecretVault;
use crate::{KuroRuntime, RuntimeError};

fn redirect_port(uri: &str) -> Option<u16> {
    uri.strip_prefix("http://127.0.0.1:")?
        .split('/')
        .next()?
        .parse()
        .ok()
}

impl KuroRuntime {
    /// The app's Keychain-backed vault. Without it, hosted connectors stay unavailable.
    pub fn set_secret_vault(&self, vault: Arc<dyn SecretVault>) {
        self.remote.set_vault(vault);
    }

    /// Points a service at a loopback mock server and trusts only that origin. Tests only.
    #[cfg(test)]
    pub(crate) fn override_remote_endpoint(
        &self,
        service: &str,
        mcp_url: &str,
    ) -> Result<(), RuntimeError> {
        crate::remote_http::check_endpoint(mcp_url)?;
        self.remote
            .set_endpoint(RemoteService::parse(service)?, mcp_url.to_string());
        Ok(())
    }

    pub fn remote_connector_statuses(&self) -> Result<Vec<RemoteConnectorStatus>, RuntimeError> {
        RemoteService::ALL
            .iter()
            .map(|s| Ok(status_of(*s, self.remote.load(*s)?.as_ref())))
            .collect()
    }

    /// Prepares a browser sign-in and returns the page to open. Call `finish_remote_sign_in` next.
    pub fn begin_remote_sign_in(
        &self,
        ticket_seq: u64,
        service: &str,
    ) -> Result<String, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let service = RemoteService::parse(service)?;
        let generation = self.remote.next_generation();
        let http = &self.remote.http;
        let server = discover(http, &self.remote.trust(service), service.scope_override())?;
        ticket.check()?;
        let stored = self.remote.load(service)?.unwrap_or_default();
        let loopback = Loopback::bind(stored.redirect_uri.as_deref().and_then(redirect_port))?;
        // Reuse the registration only when the server, its token endpoint, and the exact redirect
        // URI still match. A new registration is not saved here: it is saved only together with
        // the grant made for it, so an old grant is never paired with new endpoint metadata.
        let reusable = stored.issuer.as_deref() == Some(server.issuer.as_str())
            && stored.token_endpoint.as_deref() == Some(server.token_endpoint.as_str())
            && stored.redirect_uri.as_deref() == Some(loopback.redirect_uri.as_str());
        let client = match stored.client().filter(|_| reusable) {
            Some(client) => client,
            None => register(http, &server, &loopback.redirect_uri)?,
        };
        ticket.check()?;
        let verifier = random_token()?;
        let state = random_token()?;
        let url = authorize_url(
            &server,
            &client,
            &loopback.redirect_uri,
            &pkce_challenge(&verifier),
            &state,
        );
        *lock(&self.remote.pending) = Some(PendingSignIn {
            service,
            loopback,
            verifier,
            state,
            server,
            client,
            generation,
        });
        Ok(url)
    }

    /// Waits for the browser to return, then exchanges the code and saves the tokens.
    pub fn finish_remote_sign_in(
        &self,
        ticket_seq: u64,
        service: &str,
    ) -> Result<RemoteConnectorStatus, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let service = RemoteService::parse(service)?;
        let pending = lock(&self.remote.pending)
            .take()
            .filter(|p| p.service == service)
            .ok_or_else(|| RuntimeError::Validation("Start connecting again.".into()))?;
        let expect = Expect {
            state: &pending.state,
            issuer: &pending.server.issuer,
            iss_required: pending.server.iss_required,
        };
        let code = pending.loopback.wait(&ticket, &expect)?;
        let redirect = pending.loopback.redirect_uri.clone();
        let tokens = exchange_code(
            &self.remote.http,
            &pending.server,
            &pending.client,
            &code,
            &pending.verifier,
            &redirect,
        )
        .map_err(|e| match e {
            TokenFail::InvalidGrant => {
                RuntimeError::Provider("Sign-in expired. Try connecting again.".into())
            }
            TokenFail::Other(e) => e,
        })?;
        let stored = {
            let guard = self.remote.exclusive()?;
            // Cancel or Disconnect may have happened while the code was being exchanged. Then
            // the new grant is revoked and never saved, so the user's choice sticks.
            if ticket.check().is_err() || self.remote.generation() != pending.generation {
                drop(guard);
                revoke_grant(&self.remote.http, &pending.server, &pending.client, &tokens);
                return Err(RuntimeError::Cancelled);
            }
            let mut stored = self.remote.load(service)?.unwrap_or_default();
            stored.api_key = false;
            stored.needs_reconnect = false;
            stored.access_token = tokens.access_token;
            stored.refresh_token = tokens.refresh_token;
            stored.expires_at = tokens.expires_at;
            stored.set_client(&pending.server, &pending.client, &redirect);
            stored.account_label = tokens.workspace_name.map(|n| one_line(&n, &[]));
            self.remote.save(service, &stored)?;
            stored
        };
        if service == RemoteService::Notion && stored.account_label.is_none() {
            let _ = self.label_notion_workspace(&ticket);
        }
        Ok(status_of(
            service,
            self.remote.load(service)?.as_ref().or(Some(&stored)),
        ))
    }

    /// Best effort: names the connected Notion workspace for the Settings card.
    fn label_notion_workspace(
        &self,
        ticket: &crate::ai_process::RunTicket,
    ) -> Result<(), RuntimeError> {
        let name = self.with_remote_session(RemoteService::Notion, ticket, |mcp, secrets| {
            let reply = mcp.call(notion::GET_SELF, json!({}))?;
            let value = result_json(&reply).unwrap_or(Value::Null);
            Ok(value["workspace"]["name"]
                .as_str()
                .map(|n| one_line(n, secrets)))
        })?;
        let _guard = self.remote.exclusive()?;
        if let (Some(name), Some(mut stored)) = (
            name.filter(|n| !n.is_empty()),
            self.remote.load(RemoteService::Notion)?,
        ) {
            stored.account_label = Some(name);
            self.remote.save(RemoteService::Notion, &stored)?;
        }
        Ok(())
    }

    /// Linear only: checks the key against the server, then keeps it in the vault.
    pub fn connect_remote_api_key(
        &self,
        ticket_seq: u64,
        service: &str,
        api_key: &str,
    ) -> Result<RemoteConnectorStatus, RuntimeError> {
        let service = RemoteService::parse(service)?;
        if service != RemoteService::Linear {
            return Err(RuntimeError::Validation(
                "Only Linear accepts an API key.".into(),
            ));
        }
        let key = api_key.trim();
        if !(8..=512).contains(&key.len())
            || key.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(RuntimeError::Validation(
                "That does not look like a Linear API key.".into(),
            ));
        }
        let ticket = self.connector_ticket(ticket_seq)?;
        // A browser sign-in still waiting must not overwrite the key afterwards.
        self.remote.next_generation();
        let secrets = vec![key.to_string()];
        let url = self.remote.url(service);
        match RemoteMcp::open(&self.remote.http, &url, key, &ticket, &secrets) {
            Ok(_) => {}
            Err(McpFail::Unauthorized) => {
                return Err(RuntimeError::Validation(
                    "Linear did not accept that API key.".into(),
                ));
            }
            Err(McpFail::Other(e)) => return Err(e),
        }
        let _guard = self.remote.exclusive()?;
        if let Some(old) = self.remote.load(service)? {
            self.revoke_stored(service, &old);
        }
        let stored = Stored {
            api_key: true,
            access_token: key.to_string(),
            ..Stored::default()
        };
        self.remote.save(service, &stored)?;
        Ok(status_of(service, Some(&stored)))
    }

    fn revoke_stored(&self, service: RemoteService, stored: &Stored) -> RemoteRevokeOutcome {
        let tokens: Vec<(&str, &str)> = stored
            .refresh_token
            .iter()
            .map(|t| (t.as_str(), "refresh_token"))
            .chain(
                Some((stored.access_token.as_str(), "access_token")).filter(|(t, _)| !t.is_empty()),
            )
            .collect();
        if tokens.is_empty() {
            return RemoteRevokeOutcome::NotNeeded;
        }
        let endpoint = stored
            .revocation_endpoint
            .as_deref()
            .filter(|e| self.remote.trust(service).allows(e));
        let (Some(endpoint), Some(client), false) = (endpoint, stored.client(), stored.api_key)
        else {
            return RemoteRevokeOutcome::NotSupported;
        };
        // Every token is attempted, so a failed refresh-token revoke still revokes the access token.
        let all_ok = tokens.iter().fold(true, |ok, (token, hint)| {
            revoke(&self.remote.http, endpoint, &client, token, hint) && ok
        });
        if all_ok {
            RemoteRevokeOutcome::Revoked
        } else {
            RemoteRevokeOutcome::Failed
        }
    }

    /// Removes the sign-in from this Mac and reports separately whether the service revoked it.
    pub fn disconnect_remote(&self, service: &str) -> Result<RemoteDisconnectResult, RuntimeError> {
        let service = RemoteService::parse(service)?;
        // A sign-in still waiting or mid-exchange sees the new generation and throws its grant away.
        self.remote.next_generation();
        {
            let mut pending = lock(&self.remote.pending);
            if pending.as_ref().is_some_and(|p| p.service == service) {
                *pending = None;
            }
        }
        let _guard = self.remote.exclusive()?;
        let revoke = match self.remote.load(service)? {
            Some(stored) => self.revoke_stored(service, &stored),
            None => RemoteRevokeOutcome::NotNeeded,
        };
        self.remote.delete(service)?;
        Ok(RemoteDisconnectResult {
            status: status_of(service, None),
            revoke,
        })
    }

    /// Notion databases the user can pick: recent ones, or search results for `query`.
    pub fn list_notion_databases(
        &self,
        ticket_seq: u64,
        query: &str,
    ) -> Result<Vec<RemoteDatabaseOption>, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let found = self.with_remote_session(RemoteService::Notion, &ticket, |mcp, secrets| {
            let (tool, args) = notion::list_arguments(query);
            let reply = mcp.call(tool, args)?;
            Ok(notion::database_options(
                &result_json(&reply).unwrap_or(Value::Null),
                secrets,
            ))
        })?;
        ticket.check()?;
        Ok(found
            .into_iter()
            .map(|(url, title)| RemoteDatabaseOption { url, title })
            .collect())
    }

    pub fn choose_notion_database(
        &self,
        url: &str,
        title: &str,
    ) -> Result<RemoteConnectorStatus, RuntimeError> {
        let url = url.trim();
        let valid = !url.is_empty()
            && url.len() <= 512
            && !url.chars().any(|c| c.is_whitespace() || c.is_control())
            && (url.starts_with("https://") || url.starts_with("collection://"));
        if !valid {
            return Err(RuntimeError::Validation(
                "That Notion database link is not valid.".into(),
            ));
        }
        let service = RemoteService::Notion;
        let _guard = self.remote.exclusive()?;
        let mut stored = self
            .remote
            .load(service)?
            .filter(|s| !s.access_token.is_empty())
            .ok_or_else(|| RuntimeError::Validation("Connect Notion first.".into()))?;
        stored.notion_database_url = Some(url.to_string());
        stored.notion_database_title = Some(one_line(title, &[])).filter(|t| !t.is_empty());
        self.remote.save(service, &stored)?;
        Ok(status_of(service, Some(&stored)))
    }

    /// Runs the service's preset and returns import drafts with link status.
    pub fn pull_remote_tasks(
        &self,
        ticket_seq: u64,
        service: &str,
    ) -> Result<McpPullResult, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let service = RemoteService::parse(service)?;
        let (mut drafts, mut truncated) = match service {
            RemoteService::Linear => {
                self.with_remote_session(service, &ticket, |mcp, secrets| {
                    let reply = mcp.call(LINEAR_LIST_ISSUES, linear_arguments())?;
                    Ok(map_linear(
                        &result_json(&reply).ok_or_else(unreadable)?,
                        secrets,
                    ))
                })?
            }
            RemoteService::Notion => {
                let stored = self.remote.load(service)?.unwrap_or_default();
                let url = stored.notion_database_url.clone().ok_or_else(|| {
                    RuntimeError::Validation(
                        "Choose a Notion database in Settings > Connected Tools first.".into(),
                    )
                })?;
                let title = stored.notion_database_title.clone().unwrap_or_default();
                self.with_remote_session(service, &ticket, |mcp, secrets| {
                    notion::pull(mcp, &url, &title, secrets)
                })?
            }
        };
        self.finish_drafts(service.connector_id(), &mut drafts, &mut truncated)?;
        ticket.check()?;
        Ok(McpPullResult {
            connector_id: service.connector_id().to_string(),
            server_name: service.label().to_string(),
            tool_name: format!("{}-open-tasks", service.key()),
            drafts,
            truncated,
        })
    }
}

/// Best effort: revokes a grant that arrived after the user cancelled or disconnected.
fn revoke_grant(
    http: &crate::remote_http::Http,
    server: &AuthServer,
    client: &Client,
    tokens: &Tokens,
) {
    if let Some(endpoint) = &server.revocation_endpoint {
        if let Some(refresh) = &tokens.refresh_token {
            revoke(http, endpoint, client, refresh, "refresh_token");
        }
        revoke(http, endpoint, client, &tokens.access_token, "access_token");
    }
}
