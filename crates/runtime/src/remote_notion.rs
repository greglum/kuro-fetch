//! Notion preset: list task databases, read a database's schema, and turn its open rows into
//! drafts. Notion rows are keyed by user-chosen property names, so the fetched schema decides
//! which properties hold the title, status, done checkbox, and due date.

use serde_json::{Map, Value, json};

use crate::RuntimeError;
use crate::connector_runtime::ExternalPullDraft;
use crate::connector_runtime::extract::{draft, external_id, one_line};
use crate::remote_mcp::{McpFail, RemoteMcp, result_json, result_text, unreadable};
use crate::remote_presets::{MAX_ITEMS, RemoteService, is_closed_name, iso_day, item_list, text};

pub(crate) const SEARCH: &str = "notion-search";
pub(crate) const LIST_PAGES: &str = "notion-list-pages";
pub(crate) const FETCH: &str = "notion-fetch";
pub(crate) const QUERY: &str = "notion-query-data-sources";
pub(crate) const GET_SELF: &str = "notion-get-self";
pub(crate) const MAX_PAGES: usize = 5;

pub(crate) fn list_arguments(query: &str) -> (&'static str, Value) {
    let query = query.trim();
    if query.is_empty() {
        (LIST_PAGES, json!({ "source": "recent", "limit": 100 }))
    } else {
        (SEARCH, json!({ "query": query, "page_size": 25 }))
    }
}

pub(crate) fn rows_arguments(data_source_url: &str, cursor: Option<&str>) -> Value {
    let mut data = json!({ "mode": "rows", "data_source_url": data_source_url, "limit": 100 });
    if let Some(c) = cursor {
        data["start_cursor"] = json!(c);
    }
    json!({ "data": data })
}

/// Databases among search or sidebar results, as (url, title).
pub(crate) fn database_options(reply: &Value, secrets: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in item_list(reply, 0)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
    {
        let is_db = matches!(
            text(item, &["type", "object"]),
            Some("database" | "data_source")
        );
        let Some(url) = text(item, &["url", "id"]).filter(|_| is_db) else {
            continue;
        };
        if url.len() > 512 || url.chars().any(char::is_control) || out.iter().any(|(u, _)| u == url)
        {
            continue;
        }
        let title = text(item, &["title", "name"]).map(|t| one_line(t, secrets));
        let title = title
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untitled database".into());
        out.push((url.to_string(), title));
    }
    out
}

/// `collection://<id>` data source URLs named in a fetched database.
pub(crate) fn data_source_urls(fetched: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (pos, _) in fetched.match_indices("collection://") {
        let id: String = fetched[pos + 13..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let url = format!("collection://{id}");
        if !id.is_empty() && !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

#[derive(Default, Debug)]
pub(crate) struct Schema {
    title: Option<String>,
    status: Option<String>,
    done_options: Vec<String>,
    checkbox: Option<String>,
    due: Option<String>,
}

impl Schema {
    pub(crate) fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.status.is_none()
            && self.checkbox.is_none()
            && self.due.is_none()
    }
}

fn named(props: &Map<String, Value>, kind: &str) -> Vec<String> {
    props
        .iter()
        .filter(|(_, p)| p["type"].as_str() == Some(kind))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Option names in the status groups that mean finished ("Complete" by default).
fn done_options(prop: &Value) -> Vec<String> {
    let options = prop["options"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for group in prop["groups"].as_array().into_iter().flatten() {
        let group_name = group["name"].as_str().unwrap_or("").to_lowercase();
        if !matches!(group_name.as_str(), "complete" | "completed" | "done") {
            continue;
        }
        let ids = group["optionIds"]
            .as_array()
            .or_else(|| group["option_ids"].as_array())
            .cloned()
            .unwrap_or_default();
        for option in &options {
            if ids.contains(&option["id"]) || ids.contains(&option["name"]) {
                out.extend(option["name"].as_str().map(str::to_lowercase));
            }
        }
    }
    out
}

/// The first JSON object in the fetched text that carries a `schema` map.
pub(crate) fn parse_schema(fetched: &str) -> Schema {
    let mut tries = 0;
    for (pos, _) in fetched.match_indices('{') {
        tries += 1;
        if tries > 400 {
            break;
        }
        let mut stream = serde_json::Deserializer::from_str(&fetched[pos..]).into_iter::<Value>();
        let Some(Ok(value)) = stream.next() else {
            continue;
        };
        let Some(props) = value["schema"]
            .as_object()
            .or_else(|| value["properties"].as_object())
        else {
            continue;
        };
        let dates = named(props, "date");
        let checkboxes = named(props, "checkbox");
        let status = named(props, "status").into_iter().next();
        return Schema {
            title: named(props, "title").into_iter().next(),
            done_options: status
                .as_ref()
                .map(|s| done_options(&props[s]))
                .unwrap_or_default(),
            status,
            checkbox: checkboxes.iter().find(|c| is_closed_name(c)).cloned(),
            due: dates
                .iter()
                .find(|d| {
                    let d = d.to_lowercase();
                    d.contains("due") || d.contains("deadline")
                })
                .or(dates.first())
                .cloned(),
        };
    }
    Schema::default()
}

fn value_name(v: Option<&Value>) -> Option<&str> {
    match v? {
        Value::String(s) => Some(s.as_str()),
        Value::Object(o) => o.get("name").and_then(Value::as_str),
        Value::Array(items) => items.first().and_then(|i| value_name(Some(i))),
        _ => None,
    }
}

fn checked(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(true))) || value_name(v) == Some("__YES__")
}

fn row_done(row: &Map<String, Value>, schema: &Schema) -> bool {
    let status_keys: Vec<&str> = match &schema.status {
        Some(s) => vec![s.as_str()],
        None => vec!["Status", "State"],
    };
    let status_done = status_keys
        .iter()
        .filter_map(|k| value_name(row.get(*k)))
        .any(|s| is_closed_name(s) || schema.done_options.contains(&s.trim().to_lowercase()));
    let box_keys: Vec<&str> = match &schema.checkbox {
        Some(c) => vec![c.as_str()],
        None => vec!["Done", "Complete", "Completed"],
    };
    status_done || box_keys.iter().any(|k| checked(row.get(*k)))
}

fn row_due(row: &Map<String, Value>, schema: &Schema) -> Option<String> {
    let names: Vec<&str> = match &schema.due {
        Some(d) => vec![d.as_str()],
        None => vec!["Due", "Due date", "Deadline"],
    };
    names.iter().find_map(|name| {
        let expanded = row
            .get(&format!("date:{name}:start"))
            .and_then(Value::as_str);
        let direct = match row.get(*name) {
            Some(Value::String(s)) => Some(s.as_str()),
            Some(Value::Object(o)) => o.get("start").and_then(Value::as_str),
            _ => None,
        };
        expanded.or(direct).and_then(iso_day)
    })
}

/// The 32-hex page ID at the end of a Notion page URL.
fn page_id(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let hex: String = path.chars().filter(char::is_ascii_hexdigit).collect();
    (hex.len() >= 32).then(|| hex[hex.len() - 32..].to_lowercase())
}

pub(crate) fn map_rows(
    rows: &[Value],
    schema: &Schema,
    database_title: &str,
    secrets: &[String],
    drafts: &mut Vec<ExternalPullDraft>,
) -> bool {
    let service = RemoteService::Notion;
    let title_keys: Vec<&str> = match &schema.title {
        Some(t) => vec![t.as_str()],
        None => vec!["Name", "Title", "Task", "Task name", "title", "name"],
    };
    for row in rows.iter().filter_map(Value::as_object) {
        let Some(title) = text(row, &title_keys).map(|t| one_line(t, secrets)) else {
            continue;
        };
        if title.is_empty() || row_done(row, schema) {
            continue;
        }
        if drafts.len() == MAX_ITEMS {
            return true;
        }
        let url = text(row, &["url"]);
        let mut item = draft(
            service.connector_id(),
            service.key(),
            service.label(),
            String::new(),
            url,
            title.clone(),
            secrets,
        );
        let source_id = url
            .and_then(page_id)
            .or_else(|| text(row, &["id"]).map(str::to_string));
        item.external_id = external_id(source_id, &title, item.external_url.as_deref(), secrets);
        item.due_date = row_due(row, schema);
        let status = schema
            .status
            .as_deref()
            .and_then(|s| value_name(row.get(s)))
            .map(|s| one_line(s, secrets))
            .filter(|s| !s.is_empty());
        let label = one_line(database_title, secrets);
        let detail: Vec<String> = [Some(label).filter(|l| !l.is_empty()), status]
            .into_iter()
            .flatten()
            .collect();
        item.detail = (!detail.is_empty()).then(|| detail.join(" · "));
        drafts.push(item);
    }
    false
}

/// Reads the chosen Notion database's open rows through fetch (schema) and rows queries.
pub(crate) fn pull(
    mcp: &mut RemoteMcp,
    database_url: &str,
    database_title: &str,
    secrets: &[String],
) -> Result<(Vec<ExternalPullDraft>, bool), McpFail> {
    let fetched = result_text(&mcp.call(FETCH, json!({ "id": database_url }))?);
    let source = if database_url.starts_with("collection://") {
        database_url.to_string()
    } else {
        data_source_urls(&fetched)
            .into_iter()
            .next()
            .ok_or_else(|| {
                McpFail::Other(RuntimeError::Validation(
                    "That Notion page is not a database. Choose another one.".into(),
                ))
            })?
    };
    let source_text = result_text(&mcp.call(FETCH, json!({ "id": source }))?);
    let mut schema = parse_schema(&source_text);
    if schema.is_empty() {
        schema = parse_schema(&fetched);
    }
    let mut drafts = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let reply = mcp.call(QUERY, rows_arguments(&source, cursor.as_deref()))?;
        let value = result_json(&reply).ok_or_else(unreadable)?;
        let rows = item_list(&value, 0).cloned().unwrap_or_default();
        if map_rows(&rows, &schema, database_title, secrets, &mut drafts) {
            return Ok((drafts, true));
        }
        cursor = value["next_cursor"]
            .as_str()
            .filter(|_| value["has_more"] != json!(false))
            .map(str::to_string);
        if cursor.is_none() {
            return Ok((drafts, false));
        }
    }
    Ok((drafts, cursor.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FETCHED: &str = r#"<data-source url="collection://1f2e3d4c-0000-4000-8000-00000000abcd">
<data-source-state>{"name":"Tasks","schema":{"Task name":{"type":"title"},
"Stage":{"type":"status","options":[{"id":"o1","name":"Not started"},{"id":"o2","name":"Shipped"}],
"groups":[{"name":"To-do","optionIds":["o1"]},{"name":"Complete","optionIds":["o2"]}]},
"Due":{"type":"date"},"Done":{"type":"checkbox"}}}</data-source-state>"#;

    #[test]
    fn notion_skips_done_rows_using_the_schema() {
        assert_eq!(
            data_source_urls(FETCHED),
            ["collection://1f2e3d4c-0000-4000-8000-00000000abcd"]
        );
        let schema = parse_schema(FETCHED);
        let rows = vec![
            json!({ "url": "https://www.notion.so/Plan-launch-0123456789abcdef0123456789abcdef",
                    "Task name": "Plan launch", "Stage": "Not started", "date:Due:start": "2026-12-15", "Done": "__NO__" }),
            json!({ "url": "https://www.notion.so/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "Task name": "Renamed done", "Stage": "Shipped" }),
            json!({ "url": "https://www.notion.so/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Task name": "Checked off", "Done": "__YES__" }),
            json!({ "url": "https://www.notion.so/cccccccccccccccccccccccccccccccc", "Task name": "Plain done", "Stage": "Done" }),
        ];
        let mut drafts = Vec::new();
        assert!(!map_rows(&rows, &schema, "Tasks", &[], &mut drafts));
        assert_eq!(drafts.len(), 1);
        let d = &drafts[0];
        assert_eq!(d.text_md, "Plan launch");
        assert_eq!(d.connector_id, "remote:notion");
        assert_eq!(d.external_id, "0123456789abcdef0123456789abcdef");
        assert_eq!(d.due_date.as_deref(), Some("2026-12-15"));
        assert_eq!(d.detail.as_deref(), Some("Tasks · Not started"));
    }

    #[test]
    fn lists_only_databases() {
        let reply = json!({ "results": [
            { "type": "page", "title": "Notes", "url": "https://www.notion.so/p1" },
            { "type": "database", "title": "Team Tasks", "url": "https://www.notion.so/db1" }
        ]});
        assert_eq!(
            database_options(&reply, &[]),
            [(
                "https://www.notion.so/db1".to_string(),
                "Team Tasks".to_string()
            )]
        );
    }
}
