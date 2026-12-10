//! Loopback mock of a hosted MCP server and its OAuth authorization server, for tests only.
//! It answers discovery, registration, token, revocation, and MCP requests with canned data.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::remote_oauth::pkce_challenge;

#[derive(Default)]
pub(crate) struct MockState {
    pub(crate) base: String,
    pub(crate) access: String,
    pub(crate) refresh: String,
    pub(crate) api_key: String,
    pub(crate) generation: u32,
    pub(crate) challenge: String,
    pub(crate) code: String,
    pub(crate) revoked: Vec<String>,
    pub(crate) registrations: u32,
    pub(crate) issues: Value,
    /// Fields merged into the protected-resource and authorization-server documents
    /// (a `null` removes the field), to serve untrusted or mismatched metadata.
    pub(crate) prm_patch: Value,
    pub(crate) as_patch: Value,
    /// Replaces the `resource_metadata` URL in the 401 challenge.
    pub(crate) challenge_metadata: Option<String>,
    /// Status line for /revoke, to simulate a failing revocation.
    pub(crate) revoke_status: Option<&'static str>,
    /// Runs while a token request is being answered (after the browser step).
    pub(crate) on_token: Option<Box<dyn FnOnce() + Send>>,
}

fn patched(mut doc: Value, patch: &Value) -> Value {
    if let (Some(doc), Some(patch)) = (doc.as_object_mut(), patch.as_object()) {
        for (k, v) in patch {
            if v.is_null() {
                doc.remove(k);
            } else {
                doc.insert(k.clone(), v.clone());
            }
        }
    }
    doc
}

pub(crate) struct MockServer {
    pub(crate) state: Arc<Mutex<MockState>>,
}

fn form(body: &str) -> HashMap<String, String> {
    body.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| {
            let v = crate::mcp_discovery::scrub::percent_decode_once(&v.replace('+', " "));
            (k.to_string(), v)
        })
        .collect()
}

fn respond(stream: &mut TcpStream, status: &str, headers: &[(&str, String)], body: &str) {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(body);
    let _ = stream.write_all(out.as_bytes());
}

fn read_request(
    stream: &mut TcpStream,
) -> Option<(String, String, HashMap<String, String>, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < head_end + len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
    Some((method, path, headers, body))
}

fn mcp(state: &mut MockState, body: &Value) -> Option<Value> {
    let id = body.get("id")?.clone();
    let result = match body["method"].as_str()? {
        "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} },
                                "serverInfo": { "name": "mock", "version": "1" } }),
        "tools/list" => json!({ "tools": [
            { "name": "list_issues", "annotations": { "readOnlyHint": true },
              "inputSchema": { "type": "object", "properties": { "assignee": {}, "limit": {} } } },
            { "name": "save_issue", "inputSchema": { "type": "object" } }
        ]}),
        "tools/call" => {
            assert_eq!(body["params"]["name"], "list_issues");
            assert!(
                body["params"]["arguments"].get("orderBy").is_none(),
                "unlisted args are dropped"
            );
            json!({ "content": [{ "type": "text", "text": state.issues.to_string() }] })
        }
        _ => return None,
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn handle(state: &Arc<Mutex<MockState>>, mut stream: TcpStream) {
    let Some((method, path, headers, body)) = read_request(&mut stream) else {
        return;
    };
    let mut s = state.lock().unwrap();
    let base = s.base.clone();
    let json_h = vec![("Content-Type", "application/json".to_string())];
    match (method.as_str(), path.as_str()) {
        ("POST", "/mcp") => {
            let bearer = headers
                .get("authorization")
                .and_then(|v| v.strip_prefix("Bearer "))
                .unwrap_or("");
            let ok = (!s.access.is_empty() && bearer == s.access)
                || (!s.api_key.is_empty() && bearer == s.api_key);
            if !ok {
                let metadata = s
                    .challenge_metadata
                    .clone()
                    .unwrap_or_else(|| format!("{base}/.well-known/oauth-protected-resource/mcp"));
                let challenge =
                    format!(r#"Bearer resource_metadata="{metadata}", scope="read write""#);
                return respond(
                    &mut stream,
                    "401 Unauthorized",
                    &[("WWW-Authenticate", challenge)],
                    "",
                );
            }
            let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            match mcp(&mut s, &value) {
                // Answer as an event stream to exercise SSE parsing.
                Some(reply) => respond(
                    &mut stream,
                    "200 OK",
                    &[
                        ("Content-Type", "text/event-stream".into()),
                        ("Mcp-Session-Id", "sess-1".into()),
                    ],
                    &format!("event: message\ndata: {reply}\n\n"),
                ),
                None => respond(&mut stream, "202 Accepted", &[], ""),
            }
        }
        ("GET", "/.well-known/oauth-protected-resource/mcp") => {
            let doc = json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base], "scopes_supported": ["read"] });
            let doc = patched(doc, &s.prm_patch);
            respond(&mut stream, "200 OK", &json_h, &doc.to_string());
        }
        ("GET", "/.well-known/oauth-authorization-server") => {
            let doc = json!({ "issuer": base, "authorization_endpoint": format!("{base}/authorize"),
                "token_endpoint": format!("{base}/token"), "registration_endpoint": format!("{base}/register"),
                "revocation_endpoint": format!("{base}/revoke"), "code_challenge_methods_supported": ["S256"],
                "authorization_response_iss_parameter_supported": true });
            let doc = patched(doc, &s.as_patch);
            respond(&mut stream, "200 OK", &json_h, &doc.to_string());
        }
        ("POST", "/register") => {
            s.registrations += 1;
            let req: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(req["token_endpoint_auth_method"], "none");
            assert!(
                req["redirect_uris"][0]
                    .as_str()
                    .unwrap()
                    .starts_with("http://127.0.0.1:")
            );
            respond(
                &mut stream,
                "201 Created",
                &json_h,
                &json!({ "client_id": "client-1" }).to_string(),
            );
        }
        ("POST", "/token") => {
            let f = form(&body);
            let grant_ok = match f.get("grant_type").map(String::as_str) {
                Some("authorization_code") => {
                    f.get("code") == Some(&s.code)
                        && f.get("code_verifier")
                            .is_some_and(|v| pkce_challenge(v) == s.challenge)
                        && f.get("resource") == Some(&format!("{base}/mcp"))
                }
                Some("refresh_token") => {
                    f.get("refresh_token") == Some(&s.refresh) && !s.refresh.is_empty()
                }
                _ => false,
            };
            if !grant_ok {
                return respond(
                    &mut stream,
                    "400 Bad Request",
                    &json_h,
                    r#"{"error":"invalid_grant"}"#,
                );
            }
            if let Some(hook) = s.on_token.take() {
                hook();
            }
            s.generation += 1;
            s.access = format!("access-token-SECRET-{}-abcdef0123456789", s.generation);
            s.refresh = format!("refresh-token-SECRET-{}-abcdef0123456789", s.generation);
            let doc = json!({ "access_token": s.access, "refresh_token": s.refresh, "token_type": "bearer",
                              "expires_in": 3600, "workspace_name": "Mock Workspace" });
            respond(&mut stream, "200 OK", &json_h, &doc.to_string());
        }
        ("POST", "/revoke") => {
            if let Some(status) = s.revoke_status {
                return respond(&mut stream, status, &json_h, "{}");
            }
            s.revoked.extend(form(&body).remove("token"));
            respond(&mut stream, "200 OK", &json_h, "{}");
        }
        _ => respond(&mut stream, "404 Not Found", &[], ""),
    }
}

impl MockServer {
    pub(crate) fn start(issues: Value) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let state = Arc::new(Mutex::new(MockState {
            base,
            issues,
            ..MockState::default()
        }));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle(&shared, stream);
            }
        });
        Self { state }
    }

    pub(crate) fn base(&self) -> String {
        self.state.lock().unwrap().base.clone()
    }
}
