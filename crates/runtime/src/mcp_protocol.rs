//! MCP argument parsing, tool safety classification, and `tools/call` result validation.

use serde_json::{Value, json};

use crate::RuntimeError;
use crate::connector_runtime::McpToolSafety;

const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
const MUTATING_VERBS: &str = "create add insert write update edit patch set put post delete remove \
    drop archive unarchive trash close reopen complete move assign send reply comment publish merge \
    push commit deploy exec execute run shell eval mutate upload invite share revoke grant approve \
    reject cancel trigger start stop kill";
/// Verbs that stay blocked even when a server marks the tool `readOnlyHint: true`.
const DESTRUCTIVE_VERBS: &str =
    "delete drop remove archive trash revoke exec execute run shell eval";
/// Unannotated tools pass only when the name starts with one of these.
const READ_VERBS: &str = "get list search find read show view lookup describe";
/// Free-form query tools (`read_query`) run whatever the user types, so a name alone never clears them.
const QUERY_WORDS: &str = "query sql";

pub(crate) fn parse_arguments(raw: &str) -> Result<Value, RuntimeError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(json!({}));
    }
    let invalid = || {
        RuntimeError::Validation("tool arguments must be a JSON object of at most 64 KiB".into())
    };
    // Bounded before parsing.
    if raw.len() > MAX_ARGUMENT_BYTES {
        return Err(invalid());
    }
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(invalid)
}

/// Lowercased words of a tool name, split on punctuation and camelCase boundaries.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn name_tokens(name: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for word in name.split(|c: char| !c.is_ascii_alphanumeric()) {
        let chars: Vec<char> = word.chars().collect();
        let mut token = String::new();
        for (i, &c) in chars.iter().enumerate() {
            let boundary = i > 0
                && c.is_ascii_uppercase()
                && (!chars[i - 1].is_ascii_uppercase()
                    || chars.get(i + 1).is_some_and(char::is_ascii_lowercase));
            if boundary {
                tokens.push(std::mem::take(&mut token));
            }
            token.push(c.to_ascii_lowercase());
        }
        if !token.is_empty() {
            tokens.push(token);
        }
    }
    tokens
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn classify_tool_safety(name: &str, annotations: Option<&Value>) -> McpToolSafety {
    let hint = |key: &str| {
        annotations
            .and_then(|a| a.get(key))
            .filter(|v| !v.is_null())
    };
    // A malformed hint counts against the tool.
    let destructive = hint("destructiveHint").is_some_and(|v| v.as_bool() != Some(false));
    let read_only = hint("readOnlyHint").map(|v| v.as_bool() == Some(true));
    let tokens = name_tokens(name);
    let listed = |list: &str, token: &String| list.split_whitespace().any(|v| v == token);
    let any_of = |list: &str| tokens.iter().any(|t| listed(list, t));
    // An explicit read-only hint outranks name words such as `post` in `API-post-search`.
    match read_only {
        _ if destructive => McpToolSafety::Blocked,
        Some(false) => McpToolSafety::Blocked,
        Some(true) if any_of(DESTRUCTIVE_VERBS) => McpToolSafety::Blocked,
        Some(true) => McpToolSafety::VerifiedReadOnly,
        None if any_of(MUTATING_VERBS) || any_of(QUERY_WORDS) => McpToolSafety::Blocked,
        None if tokens.first().is_some_and(|t| listed(READ_VERBS, t)) => {
            McpToolSafety::ReadHeuristic
        }
        None => McpToolSafety::Blocked,
    }
}

fn non_empty_str(v: &Value, key: &str) -> bool {
    v.get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
}

/// Validate every MCP `content` block shape, and require `structuredContent` (if present) to be an object.
pub(crate) fn is_tool_result(result: &Value) -> bool {
    if !result.is_object() {
        return false;
    }
    if result
        .get("structuredContent")
        .filter(|v| !v.is_null())
        .is_some_and(|v| !v.is_object())
    {
        return false;
    }
    let block = |b: &Value| match b.get("type").and_then(Value::as_str) {
        Some("text") => b.get("text").is_some_and(Value::is_string),
        Some("image" | "audio") => {
            b.get("data").is_some_and(Value::is_string)
                && b.get("mimeType").is_some_and(Value::is_string)
        }
        Some("resource") => b
            .get("resource")
            .and_then(Value::as_object)
            .is_some_and(|r| {
                r.get("uri")
                    .and_then(Value::as_str)
                    .is_some_and(|u| !u.is_empty())
                    && (r.get("text").is_some_and(Value::is_string)
                        || r.get("blob").is_some_and(Value::is_string))
            }),
        Some("resource_link") => non_empty_str(b, "uri") && non_empty_str(b, "name"),
        _ => false,
    };
    match result.get("content") {
        Some(Value::Array(blocks)) => blocks.iter().all(block),
        None => result
            .get("structuredContent")
            .is_some_and(Value::is_object),
        Some(_) => false,
    }
}
