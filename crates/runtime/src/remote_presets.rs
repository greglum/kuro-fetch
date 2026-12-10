//! Fixed presets for hosted connectors: which server, which read-only tool, which arguments, and
//! how its reply becomes import drafts. Users never pick a tool or type JSON.

use kuro_fetch_core::week_math::parse_iso_date;
use serde_json::{Map, Value, json};

use crate::RuntimeError;
use crate::connector_runtime::ExternalPullDraft;
use crate::connector_runtime::extract::{CLOSED_STATUSES, draft, external_id, one_line};

pub(crate) const MAX_ITEMS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RemoteService {
    Linear,
    Notion,
}

impl RemoteService {
    pub(crate) const ALL: [Self; 2] = [Self::Linear, Self::Notion];

    pub(crate) fn parse(raw: &str) -> Result<Self, RuntimeError> {
        match raw {
            "linear" => Ok(Self::Linear),
            "notion" => Ok(Self::Notion),
            _ => Err(RuntimeError::Validation(
                "Unknown connected service.".into(),
            )),
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Notion => "notion",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Notion => "Notion",
        }
    }

    /// Never derived from tokens, registrations, or workspace names, so imports stay linked
    /// across refresh, reconnect, and switching between sign-in and an API key.
    pub(crate) fn connector_id(self) -> &'static str {
        match self {
            Self::Linear => "remote:linear",
            Self::Notion => "remote:notion",
        }
    }

    /// Linear's read-only endpoint only lists read tools.
    pub(crate) fn mcp_url(self) -> &'static str {
        match self {
            Self::Linear => "https://mcp.linear.app/mcp/readonly",
            Self::Notion => "https://mcp.notion.com/mcp",
        }
    }

    /// The only origins this service's sign-in may use, for every role: protected-resource
    /// metadata, issuer, authorize, token, registration, and revocation. Both vendors serve all
    /// of them from the MCP host (their discovery documents, checked 2026-12-10).
    pub(crate) fn allowed_origins(self) -> &'static [&'static str] {
        match self {
            Self::Linear => &["https://mcp.linear.app"],
            Self::Notion => &["https://mcp.notion.com"],
        }
    }

    pub(crate) fn scope_override(self) -> Option<&'static str> {
        match self {
            Self::Linear => Some("read"),
            Self::Notion => None,
        }
    }

    pub(crate) fn vault_account(self) -> &'static str {
        match self {
            Self::Linear => "connector.linear",
            Self::Notion => "connector.notion",
        }
    }
}

pub(crate) const LINEAR_LIST_ISSUES: &str = "list_issues";

/// Open issues assigned to the signed-in user. Arguments the tool does not list are dropped.
pub(crate) fn linear_arguments() -> Value {
    json!({ "assignee": "me", "limit": 100, "includeArchived": false, "orderBy": "updatedAt" })
}

/// The first array of objects at the top level or under a common list key.
pub(crate) fn item_list(value: &Value, depth: u8) -> Option<&Vec<Value>> {
    match value {
        Value::Array(items) => Some(items),
        Value::Object(map) if depth < 3 => ["issues", "results", "nodes", "items", "pages", "data"]
            .iter()
            .find_map(|k| map.get(*k).and_then(|v| item_list(v, depth + 1))),
        _ => None,
    }
}

pub(crate) fn text<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        map.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

pub(crate) fn iso_day(raw: &str) -> Option<String> {
    raw.get(..10)
        .filter(|d| parse_iso_date(d).is_ok())
        .map(str::to_string)
}

pub(crate) fn is_closed_name(name: &str) -> bool {
    CLOSED_STATUSES.contains(&name.trim().to_lowercase().as_str())
}

/// A Linear issue is closed when its workflow type, timestamps, or status name say so.
fn linear_closed(issue: &Map<String, Value>) -> bool {
    let status = issue.get("status").or_else(|| issue.get("state"));
    let status_name = match status {
        Some(Value::String(s)) => Some(s.as_str()),
        Some(Value::Object(o)) => o.get("name").and_then(Value::as_str),
        _ => None,
    };
    let status_type = status
        .and_then(|s| s.get("type"))
        .and_then(Value::as_str)
        .or_else(|| text(issue, &["statusType", "stateType"]));
    let stamped = ["completedAt", "canceledAt", "cancelledAt", "archivedAt"]
        .iter()
        .any(|k| issue.get(*k).is_some_and(|v| !v.is_null() && v != ""));
    stamped
        || status_type.is_some_and(|t| {
            matches!(
                t.to_ascii_lowercase().as_str(),
                "completed" | "canceled" | "cancelled" | "duplicate"
            )
        })
        || status_name.is_some_and(is_closed_name)
}

pub(crate) fn map_linear(reply: &Value, secrets: &[String]) -> (Vec<ExternalPullDraft>, bool) {
    let service = RemoteService::Linear;
    let mut drafts = Vec::new();
    let mut truncated = false;
    for issue in item_list(reply, 0)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
    {
        let Some(title) = text(issue, &["title", "name"]).map(|t| one_line(t, secrets)) else {
            continue;
        };
        if title.is_empty() || linear_closed(issue) {
            continue;
        }
        if drafts.len() == MAX_ITEMS {
            truncated = true;
            break;
        }
        let identifier = text(issue, &["identifier", "key"]).map(|i| one_line(i, secrets));
        let status = match issue.get("status").or_else(|| issue.get("state")) {
            Some(Value::String(s)) => Some(s.as_str()),
            Some(Value::Object(o)) => o.get("name").and_then(Value::as_str),
            _ => None,
        }
        .map(|s| one_line(s, secrets))
        .filter(|s| !s.is_empty());
        let url = text(issue, &["url", "webUrl"]);
        let mut item = draft(
            service.connector_id(),
            service.key(),
            service.label(),
            String::new(),
            url,
            title.clone(),
            secrets,
        );
        let source_id = text(issue, &["id"])
            .or(identifier.as_deref())
            .map(str::to_string);
        item.external_id = external_id(source_id, &title, item.external_url.as_deref(), secrets);
        item.due_date = text(issue, &["dueDate", "due_date", "due"]).and_then(iso_day);
        let detail: Vec<String> = identifier.into_iter().chain(status).collect();
        item.detail = (!detail.is_empty()).then(|| detail.join(" · "));
        drafts.push(item);
    }
    (drafts, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_skips_completed_and_cancelled_issues() {
        let reply = json!({ "issues": [
            { "id": "a1", "identifier": "ENG-1", "title": "Open bug", "url": "https://linear.app/x/issue/ENG-1",
              "status": "In Progress", "dueDate": "2026-12-14T00:00:00.000Z" },
            { "id": "a2", "identifier": "ENG-2", "title": "Shipped", "status": { "name": "Released", "type": "completed" } },
            { "id": "a3", "identifier": "ENG-3", "title": "Dropped", "status": "Canceled" },
            { "id": "a4", "identifier": "ENG-4", "title": "Old", "status": "Ready", "completedAt": "2026-11-01" },
            { "id": "a5", "identifier": "ENG-5", "title": "Todo item", "state": { "name": "Todo", "type": "unstarted" } }
        ]});
        let (drafts, truncated) = map_linear(&reply, &[]);
        assert!(!truncated);
        let titles: Vec<&str> = drafts.iter().map(|d| d.text_md.as_str()).collect();
        assert_eq!(titles, ["Open bug", "Todo item"]);
        let first = &drafts[0];
        assert_eq!(first.connector_id, "remote:linear");
        assert_eq!(first.external_id, "a1");
        assert_eq!(first.due_date.as_deref(), Some("2026-12-14"));
        assert_eq!(first.detail.as_deref(), Some("ENG-1 · In Progress"));
        assert_eq!(
            first.external_url.as_deref(),
            Some("https://linear.app/x/issue/ENG-1")
        );
    }
}
