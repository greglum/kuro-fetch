//! OAuth 2.1 for hosted MCP servers, per the MCP authorization spec: protected-resource and
//! authorization-server discovery, dynamic client registration, PKCE (S256), code exchange,
//! refresh, and revocation. Token values never enter error text.

use base64::Engine;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::RuntimeError;
use crate::remote_http::{Http, HttpReply, check_endpoint, form_escape, origin};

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

fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Finds the authorization server for an MCP endpoint, following the spec's discovery order.
pub(crate) fn discover(
    http: &Http,
    mcp_url: &str,
    scope_override: Option<&str>,
) -> Result<AuthServer, RuntimeError> {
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
        prm_urls.push(url);
    }
    prm_urls.push(format!(
        "{base}/.well-known/oauth-protected-resource{}",
        path_of(mcp_url)
    ));
    prm_urls.push(format!("{base}/.well-known/oauth-protected-resource"));
    let prm = prm_urls
        .iter()
        .find_map(|u| check_endpoint(u).ok().and_then(|()| get_json(http, u)))
        .ok_or_else(|| provider("The service did not say how to sign in."))?;
    let resource = prm["resource"].as_str().unwrap_or(mcp_url).to_string();
    if !same_url(&resource, mcp_url) {
        return Err(provider(
            "The service's sign-in details do not match its address.",
        ));
    }
    let issuer = prm["authorization_servers"][0]
        .as_str()
        .ok_or_else(|| provider("The service did not name a sign-in server."))?
        .trim_end_matches('/')
        .to_string();
    check_endpoint(&issuer)?;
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
    if !meta["issuer"]
        .as_str()
        .is_some_and(|i| same_url(i, &issuer))
    {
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
            Some(url) => check_endpoint(url).map(|()| Some(url.to_string())),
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
        resource,
        scope,
    })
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

fn token_request<'a>(
    http: &Http,
    token_endpoint: &str,
    client: &'a Client,
    mut form: Vec<(&'a str, &'a str)>,
) -> Result<Tokens, TokenFail> {
    let secret = client.client_secret.as_deref();
    let basic = match (client.auth_method.as_str(), secret) {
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
    };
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

/// RFC 7009 revocation. Best effort: a failure never blocks deleting local credentials.
pub(crate) fn revoke<'a>(
    http: &Http,
    endpoint: &str,
    client: &'a Client,
    token: &'a str,
    hint: &'a str,
) {
    let mut form = vec![("token", token), ("token_type_hint", hint)];
    let basic = match (client.auth_method.as_str(), client.client_secret.as_deref()) {
        ("client_secret_basic", Some(s)) => Some((client.client_id.as_str(), s)),
        _ => {
            form.push(("client_id", &client.client_id));
            None
        }
    };
    let _ = http.post_form(endpoint, &form, basic);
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
