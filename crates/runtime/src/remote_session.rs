//! Runs preset calls on a hosted connector with a valid token: refreshes ahead of expiry, refreshes
//! once on a 401, and marks the connection "needs reconnect" when the grant is dead.

use crate::ai_process::RunTicket;
use crate::remote_mcp::{McpFail, RemoteMcp};
use crate::remote_oauth::{TokenFail, now_secs, refresh};
use crate::remote_presets::RemoteService;
use crate::remote_store::Stored;
use crate::{KuroRuntime, RuntimeError};

const REFRESH_EARLY_SECS: i64 = 120;

pub(crate) fn sign_in_again(service: RemoteService) -> RuntimeError {
    RuntimeError::Validation(format!(
        "Sign in to {} again in Settings > Connected Tools.",
        service.label()
    ))
}

impl KuroRuntime {
    fn mark_needs_reconnect(&self, service: RemoteService, stored: &mut Stored) -> RuntimeError {
        stored.clear_tokens();
        stored.needs_reconnect = true;
        match self.remote.save(service, stored) {
            Ok(()) => sign_in_again(service),
            Err(e) => e,
        }
    }

    /// Swaps in a refreshed token pair and saves it before any further request.
    fn refresh_stored(
        &self,
        service: RemoteService,
        stored: &mut Stored,
    ) -> Result<(), RuntimeError> {
        let (Some(client), Some(endpoint), Some(token)) = (
            stored.client(),
            stored.token_endpoint.clone(),
            stored.refresh_token.clone(),
        ) else {
            return Err(self.mark_needs_reconnect(service, stored));
        };
        if !self.remote.trust(service).allows(&endpoint) {
            return Err(self.mark_needs_reconnect(service, stored));
        }
        let resource = stored
            .resource
            .clone()
            .unwrap_or_else(|| self.remote.url(service));
        match refresh(&self.remote.http, &endpoint, &resource, &client, &token) {
            Ok(tokens) => {
                stored.access_token = tokens.access_token;
                if tokens.refresh_token.is_some() {
                    stored.refresh_token = tokens.refresh_token;
                }
                stored.expires_at = tokens.expires_at;
                self.remote.save(service, stored)
            }
            Err(TokenFail::InvalidGrant) => Err(self.mark_needs_reconnect(service, stored)),
            Err(TokenFail::Other(e)) => Err(e),
        }
    }

    /// Opens an MCP session for `service` and runs `work` on it, retrying once after a refresh.
    pub(crate) fn with_remote_session<T>(
        &self,
        service: RemoteService,
        ticket: &RunTicket,
        mut work: impl FnMut(&mut RemoteMcp, &[String]) -> Result<T, McpFail>,
    ) -> Result<T, RuntimeError> {
        let _guard = self.remote.exclusive()?;
        let mut stored = self.remote.load(service)?.unwrap_or_default();
        if stored.needs_reconnect {
            return Err(sign_in_again(service));
        }
        if stored.access_token.is_empty() {
            return Err(RuntimeError::Validation(format!(
                "Connect {} in Settings > Connected Tools first.",
                service.label()
            )));
        }
        let url = self.remote.url(service);
        let mut refreshed = false;
        if !stored.api_key
            && stored.refresh_token.is_some()
            && stored
                .expires_at
                .is_some_and(|t| t - now_secs() < REFRESH_EARLY_SECS)
        {
            self.refresh_stored(service, &mut stored)?;
            refreshed = true;
        }
        loop {
            ticket.check()?;
            let secrets = stored.secrets();
            let outcome = RemoteMcp::open(
                &self.remote.http,
                &url,
                &stored.access_token,
                ticket,
                &secrets,
            )
            .and_then(|mut mcp| work(&mut mcp, &secrets));
            match outcome {
                Ok(value) => return Ok(value),
                Err(McpFail::Other(e)) => return Err(e),
                Err(McpFail::Unauthorized)
                    if !refreshed && !stored.api_key && stored.refresh_token.is_some() =>
                {
                    self.refresh_stored(service, &mut stored)?;
                    refreshed = true;
                }
                Err(McpFail::Unauthorized) => {
                    return Err(self.mark_needs_reconnect(service, &mut stored));
                }
            }
        }
    }
}
