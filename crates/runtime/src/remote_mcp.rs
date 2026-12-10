//! Read-only Streamable HTTP MCP client: `initialize`, `tools/list`, then preset `tools/call`s
//! on one session. Replies may be plain JSON or a request-scoped event stream.

use serde_json::{Value, json};

use crate::RuntimeError;
use crate::ai_process::RunTicket;
use crate::connector_runtime::McpToolSafety;
use crate::mcp_client::{classify_tool_safety, is_tool_result};
use crate::mcp_discovery::scrub::server_message;
use crate::remote_http::{Http, HttpReply};

const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_TOOL_PAGES: usize = 5;

/// Why a remote MCP exchange stopped. `Unauthorized` lets the caller refresh and retry once.
pub(crate) enum McpFail {
    Unauthorized,
    Other(RuntimeError),
}

impl From<RuntimeError> for McpFail {
    fn from(e: RuntimeError) -> Self {
        Self::Other(e)
    }
}

pub(crate) struct RemoteTool {
    pub(crate) name: String,
    pub(crate) allowed: bool,
    pub(crate) input_props: Vec<String>,
}

/// Whether a preset may call a tool. Vendor prefixes such as `notion-` are dropped before the
/// shared classifier runs. The classifier blocks unannotated `query` tools because users could
/// type anything into them, and does not know `fetch` as a read verb. Presets pin both the tool
/// and its arguments, so those words are read as `list` and `get`; annotations that mark a tool
/// as writing or destructive still block it.
pub(crate) fn preset_allows(name: &str, annotations: Option<&Value>) -> bool {
    let stripped = name
        .split_once('-')
        .filter(|(prefix, _)| *prefix == "notion")
        .map_or(name, |(_, rest)| rest);
    let pinned = stripped.replace("query", "list").replace("fetch", "get");
    classify_tool_safety(&pinned, annotations) != McpToolSafety::Blocked
}

pub(crate) struct RemoteMcp<'a> {
    http: &'a Http,
    url: &'a str,
    bearer: &'a str,
    ticket: &'a RunTicket,
    secrets: &'a [String],
    session_id: Option<String>,
    protocol: String,
    next_id: i64,
    pub(crate) tools: Vec<RemoteTool>,
}

/// Picks the JSON-RPC reply with `id` out of a JSON body or an SSE stream.
fn find_reply(reply: &HttpReply, id: i64) -> Option<Value> {
    let matches =
        |v: &Value| v.get("id").and_then(Value::as_i64) == Some(id) && v.get("method").is_none();
    let pick = |v: Value| match v {
        Value::Array(items) => items.into_iter().find(|m| matches(m)),
        other if matches(&other) => Some(other),
        _ => None,
    };
    if !reply
        .content_type
        .to_ascii_lowercase()
        .starts_with("text/event-stream")
    {
        return reply.json().and_then(pick);
    }
    let mut data = String::new();
    for line in reply.body.lines().chain(std::iter::once("")) {
        if let Some(rest) = line.strip_prefix("data:") {
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
            data.push('\n');
        } else if line.is_empty() && !data.is_empty() {
            if let Some(found) = serde_json::from_str(&data).ok().and_then(pick) {
                return Some(found);
            }
            data.clear();
        }
    }
    None
}

impl<'a> RemoteMcp<'a> {
    /// Opens a session and lists the server's tools.
    pub(crate) fn open(
        http: &'a Http,
        url: &'a str,
        bearer: &'a str,
        ticket: &'a RunTicket,
        secrets: &'a [String],
    ) -> Result<Self, McpFail> {
        let mut mcp = Self {
            http,
            url,
            bearer,
            ticket,
            secrets,
            session_id: None,
            protocol: PROTOCOL_VERSION.to_string(),
            next_id: 0,
            tools: Vec::new(),
        };
        let server = mcp.rpc(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "kuro-fetch", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        match server["protocolVersion"].as_str() {
            Some(v) if !v.is_empty() && v.len() <= 32 && server["capabilities"].is_object() => {
                mcp.protocol = v.to_string();
            }
            _ => {
                return Err(McpFail::Other(RuntimeError::Provider(
                    "The service sent an unexpected greeting.".into(),
                )));
            }
        }
        mcp.notify("notifications/initialized")?;
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_TOOL_PAGES {
            let params = cursor
                .as_ref()
                .map_or(json!({}), |c| json!({ "cursor": c }));
            let page = mcp.rpc("tools/list", params)?;
            for tool in page["tools"].as_array().into_iter().flatten() {
                let Some(name) = tool["name"].as_str().filter(|n| !n.is_empty()) else {
                    continue;
                };
                mcp.tools.push(RemoteTool {
                    name: name.to_string(),
                    allowed: preset_allows(name, tool.get("annotations")),
                    input_props: tool["inputSchema"]["properties"]
                        .as_object()
                        .map(|p| p.keys().cloned().collect())
                        .unwrap_or_default(),
                });
            }
            cursor = page["nextCursor"].as_str().map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        Ok(mcp)
    }

    fn post(&mut self, body: &Value) -> Result<HttpReply, McpFail> {
        self.ticket.check()?;
        let mut headers: Vec<(&str, &str)> = vec![("MCP-Protocol-Version", &self.protocol)];
        if let Some(id) = &self.session_id {
            headers.push(("Mcp-Session-Id", id));
        }
        let reply = self
            .http
            .post_mcp(self.url, Some(self.bearer), &headers, body)?;
        self.ticket.check()?;
        if reply.status == 401 {
            return Err(McpFail::Unauthorized);
        }
        if let Some(id) = reply.session_id.as_deref().filter(|id| {
            !id.is_empty() && id.len() <= 256 && id.bytes().all(|b| (0x21..=0x7e).contains(&b))
        }) {
            self.session_id = Some(id.to_string());
        }
        if !reply.ok() {
            return Err(McpFail::Other(RuntimeError::Provider(format!(
                "The service answered with an error (HTTP {}).",
                reply.status
            ))));
        }
        Ok(reply)
    }

    fn notify(&mut self, method: &str) -> Result<(), McpFail> {
        self.post(&json!({ "jsonrpc": "2.0", "method": method, "params": {} }))
            .map(|_| ())
    }

    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, McpFail> {
        self.next_id += 1;
        let id = self.next_id;
        let reply =
            self.post(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let mut message = find_reply(&reply, id).ok_or_else(|| {
            RuntimeError::Provider("The service sent a reply Kuro Fetch could not read.".into())
        })?;
        if let Some(error) = message.get("error").filter(|e| !e.is_null()) {
            let detail = error["message"].as_str().unwrap_or("unknown error");
            return Err(McpFail::Other(RuntimeError::Provider(format!(
                "The service refused the request: {}",
                server_message(detail, self.secrets)
            ))));
        }
        message.get_mut("result").map(Value::take).ok_or_else(|| {
            McpFail::Other(RuntimeError::Provider(
                "The service sent an empty reply.".into(),
            ))
        })
    }

    pub(crate) fn tool(&self, name: &str) -> Option<&RemoteTool> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Calls a preset tool. Arguments the tool's schema does not list are dropped.
    pub(crate) fn call(&mut self, name: &str, arguments: Value) -> Result<Value, McpFail> {
        let tool = self.tool(name).ok_or_else(|| {
            RuntimeError::Provider(
                "This service no longer offers the tool Kuro Fetch reads from.".into(),
            )
        })?;
        if !tool.allowed {
            return Err(McpFail::Other(RuntimeError::Validation(
                "Kuro Fetch stopped because the service marks this tool as able to change data."
                    .into(),
            )));
        }
        let arguments = match arguments {
            Value::Object(map) if !tool.input_props.is_empty() => Value::Object(
                map.into_iter()
                    .filter(|(k, _)| tool.input_props.contains(k))
                    .collect(),
            ),
            other => other,
        };
        let result = self.rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )?;
        if !matches!(result.get("isError"), None | Some(Value::Bool(false))) {
            let detail = result["content"][0]["text"]
                .as_str()
                .unwrap_or("unknown error");
            return Err(McpFail::Other(RuntimeError::Provider(format!(
                "The service could not finish: {}",
                server_message(detail, self.secrets)
            ))));
        }
        if !is_tool_result(&result) {
            return Err(McpFail::Other(RuntimeError::Provider(
                "The service sent a reply Kuro Fetch could not read.".into(),
            )));
        }
        Ok(result)
    }
}

pub(crate) fn unreadable() -> McpFail {
    McpFail::Other(RuntimeError::Provider(
        "The service sent a reply Kuro Fetch could not read.".into(),
    ))
}

/// Text blocks of a tool result, joined, with `structuredContent` as a JSON fallback.
pub(crate) fn result_json(result: &Value) -> Option<Value> {
    for text in result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"].as_str() == Some("text"))
        .filter_map(|b| b["text"].as_str())
    {
        if let Ok(value) = serde_json::from_str::<Value>(text.trim()) {
            return Some(value);
        }
    }
    result
        .get("structuredContent")
        .filter(|v| v.is_object())
        .cloned()
}

/// All text blocks of a tool result.
pub(crate) fn result_text(result: &Value) -> String {
    result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_gate_keeps_writers_blocked() {
        assert!(preset_allows("notion-fetch", None));
        assert!(preset_allows("notion-search", None));
        assert!(preset_allows("list_issues", None));
        assert!(preset_allows(
            "notion-query-data-sources",
            Some(&json!({ "readOnlyHint": true }))
        ));
        assert!(!preset_allows(
            "notion-query-data-sources",
            Some(&json!({ "readOnlyHint": false }))
        ));
        assert!(!preset_allows("notion-update-page", None));
        assert!(!preset_allows("save_issue", None));
        assert!(!preset_allows(
            "notion-fetch",
            Some(&json!({ "destructiveHint": true }))
        ));
    }

    #[test]
    fn reads_sse_and_json_replies() {
        let sse = HttpReply {
            status: 200,
            content_type: "text/event-stream".into(),
            www_authenticate: None,
            session_id: None,
            body: "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"ok\":true}}\n\n".into(),
        };
        assert_eq!(find_reply(&sse, 3).unwrap()["result"]["ok"], json!(true));
        let plain = HttpReply {
            content_type: "application/json".into(),
            body: "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}".into(),
            ..sse
        };
        assert!(find_reply(&plain, 2).is_some());
        assert!(find_reply(&plain, 9).is_none());
    }
}
