//! Blocking HTTPS transport for hosted connectors. Requests never follow redirects (so a bearer
//! token cannot leak to another host), bodies are size-capped, and errors use fixed wording that
//! never echoes headers, bodies, or tokens.

use std::time::Duration;

use serde_json::Value;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::RuntimeError;

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const ACCEPT_MCP: &str = "application/json, text/event-stream";

pub(crate) struct HttpReply {
    pub(crate) status: u16,
    pub(crate) content_type: String,
    pub(crate) www_authenticate: Option<String>,
    pub(crate) session_id: Option<String>,
    pub(crate) body: String,
}

impl HttpReply {
    pub(crate) fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub(crate) fn json(&self) -> Option<Value> {
        serde_json::from_str(&self.body).ok()
    }
}

/// The scheme and host of an absolute URL, lowercased, with any port kept on the host.
pub(crate) fn scheme_and_host(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

fn host_without_port(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("");
    }
    authority.split(':').next().unwrap_or("")
}

pub(crate) fn is_loopback_host(authority: &str) -> bool {
    let host = host_without_port(authority);
    host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// `https`, or `http` only on a loopback host, per the MCP authorization spec.
pub(crate) fn check_endpoint(url: &str) -> Result<(), RuntimeError> {
    match scheme_and_host(url) {
        Some((scheme, _)) if scheme == "https" => Ok(()),
        Some((scheme, host)) if scheme == "http" && is_loopback_host(&host) => Ok(()),
        _ => Err(RuntimeError::Validation(
            "The sign-in service gave an address that is not secure.".into(),
        )),
    }
}

/// `scheme://host` of a URL.
pub(crate) fn origin(url: &str) -> Option<String> {
    scheme_and_host(url).map(|(s, h)| format!("{s}://{h}"))
}

/// Percent-encodes everything except RFC 3986 unreserved characters.
pub(crate) fn form_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) struct Http {
    agent: Agent,
}

impl Http {
    pub(crate) fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(TIMEOUT))
            .tls_config(tls)
            .user_agent(concat!("kuro-fetch/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self { agent }
    }

    fn unreachable(url: &str) -> RuntimeError {
        let host = scheme_and_host(url).map_or_else(|| "the service".to_string(), |(_, h)| h);
        RuntimeError::Provider(format!("Could not reach {host}. Check your connection."))
    }

    fn finish(
        url: &str,
        result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<HttpReply, RuntimeError> {
        let mut response = result.map_err(|e| match e {
            ureq::Error::Timeout(_) => {
                RuntimeError::Timeout("The service took too long to answer.".into())
            }
            _ => Self::unreachable(url),
        })?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let status = response.status().as_u16();
        let content_type = header("content-type").unwrap_or_default();
        let www_authenticate = header("www-authenticate");
        let session_id = header("mcp-session-id");
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_string()
            .map_err(|_| {
                RuntimeError::Provider("The service sent a reply that was too large.".into())
            })?;
        Ok(HttpReply {
            status,
            content_type,
            www_authenticate,
            session_id,
            body,
        })
    }

    pub(crate) fn get(&self, url: &str) -> Result<HttpReply, RuntimeError> {
        check_endpoint(url)?;
        let result = self
            .agent
            .get(url)
            .header("Accept", "application/json")
            .call();
        Self::finish(url, result)
    }

    /// One JSON-RPC POST to a Streamable HTTP MCP endpoint.
    pub(crate) fn post_mcp(
        &self,
        url: &str,
        bearer: Option<&str>,
        headers: &[(&str, &str)],
        body: &Value,
    ) -> Result<HttpReply, RuntimeError> {
        check_endpoint(url)?;
        let mut request = self
            .agent
            .post(url)
            .header("Accept", ACCEPT_MCP)
            .header("Content-Type", "application/json");
        if let Some(token) = bearer {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        Self::finish(url, request.send(body.to_string()))
    }

    pub(crate) fn post_json(&self, url: &str, body: &Value) -> Result<HttpReply, RuntimeError> {
        check_endpoint(url)?;
        let result = self
            .agent
            .post(url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .send(body.to_string());
        Self::finish(url, result)
    }

    pub(crate) fn post_form(
        &self,
        url: &str,
        form: &[(&str, &str)],
        basic_auth: Option<(&str, &str)>,
    ) -> Result<HttpReply, RuntimeError> {
        check_endpoint(url)?;
        let mut request = self.agent.post(url).header("Accept", "application/json");
        if let Some((id, secret)) = basic_auth {
            use base64::Engine;
            let raw = format!("{}:{}", form_escape(id), form_escape(secret));
            let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
            request = request.header("Authorization", &format!("Basic {encoded}"));
        }
        Self::finish(url, request.send_form(form.iter().copied()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_loopback_http_is_allowed() {
        assert!(check_endpoint("https://mcp.linear.app/mcp").is_ok());
        assert!(check_endpoint("http://127.0.0.1:4100/mcp").is_ok());
        assert!(check_endpoint("http://[::1]:4100/mcp").is_ok());
        assert!(check_endpoint("http://mcp.linear.app/mcp").is_err());
        assert!(check_endpoint("http://127.0.0.1.evil.test/mcp").is_err());
        assert!(check_endpoint("https://user@host/mcp").is_err());
        assert!(check_endpoint("ftp://host/x").is_err());
    }
}
