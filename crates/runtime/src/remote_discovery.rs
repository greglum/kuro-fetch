//! Authorization discovery for a hosted MCP server, pinned to the origins each preset trusts.
//! Every URL that discovery would follow or store (resource metadata, issuer, authorize, token,
//! registration, revocation) must sit on an allowlisted https origin before it is used, the
//! protected-resource `resource` must equal the MCP URL exactly, and the authorization server's
//! `issuer` must equal the issuer the resource named.

use serde_json::{Value, json};

use crate::RuntimeError;
use crate::remote_http::{Http, HttpReply, check_endpoint, origin};
use crate::remote_oauth::AuthServer;

/// The MCP endpoint and the origins its sign-in may use.
pub(crate) struct Trust {
    pub(crate) mcp_url: String,
    origins: Vec<String>,
}

fn provider(msg: &str) -> RuntimeError {
    RuntimeError::Provider(msg.to_string())
}

fn untrusted() -> RuntimeError {
    provider("The service pointed sign-in to an address Kuro Fetch does not trust.")
}

impl Trust {
    pub(crate) fn new(mcp_url: String, origins: Vec<String>) -> Self {
        Self { mcp_url, origins }
    }

    /// Secure scheme and an exact origin match (scheme, host, and port).
    pub(crate) fn allows(&self, url: &str) -> bool {
        check_endpoint(url).is_ok() && origin(url).is_some_and(|o| self.origins.contains(&o))
    }

    pub(crate) fn require(&self, url: &str) -> Result<(), RuntimeError> {
        if self.allows(url) {
            Ok(())
        } else {
            Err(untrusted())
        }
    }
}

/// `key="value"` or `key=value` from a `WWW-Authenticate: Bearer ...` header.
pub(crate) fn challenge_param(header: &str, key: &str) -> Option<String> {
    let mut rest = header;
    while let Some(pos) = rest.find(key) {
        let before_ok = pos == 0 || matches!(rest.as_bytes()[pos - 1], b' ' | b',');
        let after = &rest[pos + key.len()..];
        if before_ok && let Some(value) = after.trim_start().strip_prefix('=') {
            let value = value.trim_start();
            return Some(match value.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next().unwrap_or("").to_string(),
                None => value.split([',', ' ']).next().unwrap_or("").to_string(),
            });
        }
        rest = after;
    }
    None
}

fn path_of(url: &str) -> String {
    let after = url.split_once("://").map_or(url, |(_, r)| r);
    let path = after.find('/').map_or("", |i| &after[i..]);
    path.split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string()
}

fn get_json(http: &Http, url: &str) -> Option<Value> {
    http.get(url)
        .ok()
        .filter(HttpReply::ok)
        .and_then(|r| r.json())
}

/// Finds the authorization server for an MCP endpoint, following the spec's discovery order.
pub(crate) fn discover(
    http: &Http,
    trust: &Trust,
    scope_override: Option<&str>,
) -> Result<AuthServer, RuntimeError> {
    let mcp_url = trust.mcp_url.as_str();
    trust.require(mcp_url)?;
    let probe = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "kuro-fetch", "version": env!("CARGO_PKG_VERSION") } } });
    let challenge = http
        .post_mcp(mcp_url, None, &[], &probe)?
        .www_authenticate
        .unwrap_or_default();
    let base = origin(mcp_url).ok_or_else(|| provider("The service address is not valid."))?;
    let mut prm_urls = Vec::new();
    if let Some(url) = challenge_param(&challenge, "resource_metadata") {
        // Checked before it is fetched: the challenge is server-controlled text.
        trust.require(&url)?;
        prm_urls.push(url);
    }
    prm_urls.push(format!(
        "{base}/.well-known/oauth-protected-resource{}",
        path_of(mcp_url)
    ));
    prm_urls.push(format!("{base}/.well-known/oauth-protected-resource"));
    let prm = prm_urls
        .iter()
        .find_map(|u| get_json(http, u))
        .ok_or_else(|| provider("The service did not say how to sign in."))?;
    if prm["resource"].as_str() != Some(mcp_url) {
        return Err(provider(
            "The service's sign-in details do not match its address.",
        ));
    }
    let issuer = prm["authorization_servers"][0]
        .as_str()
        .ok_or_else(|| provider("The service did not name a sign-in server."))?
        .to_string();
    trust.require(&issuer)?;
    let as_origin =
        origin(&issuer).ok_or_else(|| provider("The sign-in server address is not valid."))?;
    let as_path = path_of(&issuer);
    let candidates = if as_path.is_empty() {
        vec![
            format!("{as_origin}/.well-known/oauth-authorization-server"),
            format!("{as_origin}/.well-known/openid-configuration"),
        ]
    } else {
        vec![
            format!("{as_origin}/.well-known/oauth-authorization-server{as_path}"),
            format!("{as_origin}/.well-known/openid-configuration{as_path}"),
            format!("{issuer}/.well-known/openid-configuration"),
        ]
    };
    let meta = candidates
        .iter()
        .find_map(|u| get_json(http, u))
        .ok_or_else(|| provider("Could not read the sign-in server's settings."))?;
    if meta["issuer"].as_str() != Some(issuer.as_str()) {
        return Err(provider(
            "The sign-in server's settings do not match its address.",
        ));
    }
    let s256 = meta["code_challenge_methods_supported"]
        .as_array()
        .is_some_and(|m| m.iter().any(|v| v == "S256"));
    if !s256 {
        return Err(provider(
            "The sign-in server does not support secure (PKCE) sign-in.",
        ));
    }
    let endpoint = |key: &str| -> Result<Option<String>, RuntimeError> {
        match meta[key].as_str() {
            Some(url) => trust.require(url).map(|()| Some(url.to_string())),
            None => Ok(None),
        }
    };
    let scope = scope_override.map(str::to_string).or_else(|| {
        challenge_param(&challenge, "scope")
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let list: Vec<&str> = prm["scopes_supported"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                (!list.is_empty()).then(|| list.join(" "))
            })
    });
    Ok(AuthServer {
        authorization_endpoint: endpoint("authorization_endpoint")?
            .ok_or_else(|| provider("The sign-in server has no sign-in page."))?,
        token_endpoint: endpoint("token_endpoint")?
            .ok_or_else(|| provider("The sign-in server has no token address."))?,
        registration_endpoint: endpoint("registration_endpoint")?,
        revocation_endpoint: endpoint("revocation_endpoint")?,
        iss_required: meta["authorization_response_iss_parameter_supported"] == json!(true),
        issuer,
        resource: mcp_url.to_string(),
        scope,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_challenge_params() {
        let h = r#"Bearer realm="OAuth", resource_metadata="https://x.test/.well-known/oauth-protected-resource/mcp", scope="read write""#;
        assert_eq!(
            challenge_param(h, "resource_metadata").as_deref(),
            Some("https://x.test/.well-known/oauth-protected-resource/mcp")
        );
        assert_eq!(challenge_param(h, "scope").as_deref(), Some("read write"));
        assert_eq!(challenge_param(h, "error"), None);
    }
}
