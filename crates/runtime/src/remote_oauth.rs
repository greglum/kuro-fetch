//! OAuth 2.1 for hosted MCP servers, per the MCP authorization spec: dynamic client
//! registration, PKCE (S256), code exchange, refresh, and revocation. Discovery lives in
//! `remote_discovery`. Token values never enter error text.

use base64::Engine;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::RuntimeError;
use crate::remote_http::{Http, form_escape};

pub(crate) struct AuthServer {
    pub(crate) issuer: String,
    pub(crate) authorization_endpoint: String,
    pub(crate) token_endpoint: String,
    pub(crate) registration_endpoint: Option<String>,
    pub(crate) revocation_endpoint: Option<String>,
    pub(crate) resource: String,
    pub(crate) scope: Option<String>,
    pub(crate) iss_required: bool,
}

pub(crate) struct Client {
    pub(crate) client_id: String,
    pub(crate) client_secret: Option<String>,
    pub(crate) auth_method: String,
}

pub(crate) struct Tokens {
    pub(crate) access_token: String,
    pub(crate) refresh_token: Option<String>,
    pub(crate) expires_at: Option<i64>,
    pub(crate) workspace_name: Option<String>,
}

pub(crate) enum TokenFail {
    /// The grant is dead (revoked, expired, or replayed). The user must sign in again.
    InvalidGrant,
    Other(RuntimeError),
}

impl From<RuntimeError> for TokenFail {
    fn from(e: RuntimeError) -> Self {
        Self::Other(e)
    }
}

fn provider(msg: &str) -> RuntimeError {
    RuntimeError::Provider(msg.to_string())
}

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 32 random bytes, base64url without padding (a 43-character PKCE verifier or state).
pub(crate) fn random_token() -> Result<String, RuntimeError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| provider("Could not create a secure sign-in code."))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn pkce_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// RFC 7591 dynamic registration as a public client with a loopback redirect.
pub(crate) fn register(
    http: &Http,
    server: &AuthServer,
    redirect_uri: &str,
) -> Result<Client, RuntimeError> {
    let endpoint = server
        .registration_endpoint
        .as_deref()
        .ok_or_else(|| provider("This service does not let new apps sign in yet."))?;
    let mut body = json!({
        "client_name": "Kuro Fetch",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if let Some(scope) = &server.scope {
        body["scope"] = json!(scope);
    }
    let reply = http.post_json(endpoint, &body)?;
    let value = reply
        .json()
        .filter(|_| reply.ok())
        .ok_or_else(|| provider("The service would not register Kuro Fetch. Try again later."))?;
    let client_id = value["client_id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 512)
        .ok_or_else(|| provider("The service sent an incomplete registration."))?;
    Ok(Client {
        client_id: client_id.to_string(),
        client_secret: value["client_secret"].as_str().map(str::to_string),
        auth_method: value["token_endpoint_auth_method"]
            .as_str()
            .unwrap_or("none")
            .to_string(),
    })
}

pub(crate) fn authorize_url(
    server: &AuthServer,
    client: &Client,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
) -> String {
    let mut params = vec![
        ("response_type", "code"),
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", redirect_uri),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("resource", server.resource.as_str()),
    ];
    if let Some(scope) = &server.scope {
        params.push(("scope", scope));
    }
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={}", form_escape(v)))
        .collect();
    let sep = if server.authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    format!("{}{sep}{}", server.authorization_endpoint, query.join("&"))
}

/// Adds the registered token-endpoint client authentication to a form request; returns the
/// HTTP Basic credentials when the client registered `client_secret_basic`.
fn client_auth<'a>(
    client: &'a Client,
    form: &mut Vec<(&'a str, &'a str)>,
) -> Option<(&'a str, &'a str)> {
    match (client.auth_method.as_str(), client.client_secret.as_deref()) {
        ("client_secret_basic", Some(s)) => Some((client.client_id.as_str(), s)),
        ("client_secret_post", Some(s)) => {
            form.push(("client_id", &client.client_id));
            form.push(("client_secret", s));
            None
        }
        _ => {
            form.push(("client_id", &client.client_id));
            None
        }
    }
}

fn token_request<'a>(
    http: &Http,
    token_endpoint: &str,
    client: &'a Client,
    mut form: Vec<(&'a str, &'a str)>,
) -> Result<Tokens, TokenFail> {
    let basic = client_auth(client, &mut form);
    let reply = http.post_form(token_endpoint, &form, basic)?;
    let value = reply.json().unwrap_or(Value::Null);
    if !reply.ok() {
        return Err(match value["error"].as_str() {
            Some("invalid_grant") => TokenFail::InvalidGrant,
            _ => TokenFail::Other(provider("The sign-in server refused the request.")),
        });
    }
    let access = value["access_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 8192)
        .ok_or_else(|| provider("The sign-in server sent no access token."))?;
    if value["token_type"]
        .as_str()
        .is_some_and(|t| !t.eq_ignore_ascii_case("bearer"))
    {
        return Err(provider("The sign-in server sent an unsupported token type.").into());
    }
    Ok(Tokens {
        access_token: access.to_string(),
        refresh_token: value["refresh_token"].as_str().map(str::to_string),
        expires_at: value["expires_in"].as_i64().map(|s| now_secs() + s),
        workspace_name: value["workspace_name"]
            .as_str()
            .filter(|n| !n.trim().is_empty())
            .map(str::to_string),
    })
}

pub(crate) fn exchange_code(
    http: &Http,
    server: &AuthServer,
    client: &Client,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<Tokens, TokenFail> {
    let form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
        ("resource", server.resource.as_str()),
    ];
    token_request(http, &server.token_endpoint, client, form)
}

pub(crate) fn refresh(
    http: &Http,
    token_endpoint: &str,
    resource: &str,
    client: &Client,
    refresh_token: &str,
) -> Result<Tokens, TokenFail> {
    let form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("resource", resource),
    ];
    token_request(http, token_endpoint, client, form)
}

/// RFC 7009 revocation with the registered client authentication. True only on a 2xx reply.
pub(crate) fn revoke<'a>(
    http: &Http,
    endpoint: &str,
    client: &'a Client,
    token: &'a str,
    hint: &'a str,
) -> bool {
    let mut form = vec![("token", token), ("token_type_hint", hint)];
    let basic = client_auth(client, &mut form);
    http.post_form(endpoint, &form, basic)
        .is_ok_and(|reply| reply.ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let a = random_token().unwrap();
        assert_eq!(a.len(), 43);
        assert_ne!(a, random_token().unwrap());
    }
}
