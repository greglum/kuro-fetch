//! Normalization of pulled external items into bounded, credential-scrubbed pull drafts.

use kuro_fetch_core::ExternalLinkState;
use kuro_fetch_core::week_math::{extract_trailing_duration, parse_iso_date, stable_id};
use serde_json::{Map, Value};
use std::collections::HashSet;

use super::ExternalPullDraft;
use crate::mcp_discovery::scrub::{contains_launch_secret, sanitize_reply_url, scrub_reply_text};

const MAX_EXTRACTED: usize = 1_000;
const MAX_TITLE_CHARS: usize = 500;
const LIST_KEYS: [&str; 7] = [
    "items", "results", "tasks", "issues", "pages", "records", "data",
];
/// Whole status names (trimmed, lowercased) that mean the item no longer needs doing. Exact
/// matches only, so "Not done" stays open.
pub(crate) const CLOSED_STATUSES: [&str; 12] = [
    "done",
    "closed",
    "complete",
    "completed",
    "cancelled",
    "canceled",
    "resolved",
    "archived",
    "merged",
    "duplicate",
    "won't do",
    "wontfix",
];
const CLOSED_FLAGS: [&str; 5] = ["done", "completed", "is_completed", "closed", "checked"];

/// A `status`/`state` string (or its nested `name`) or a true done flag marks a closed item.
fn is_closed(map: &Map<String, Value>) -> bool {
    let named = ["status", "state"].iter().find_map(|k| match map.get(*k)? {
        Value::String(s) => Some(s.as_str()),
        Value::Object(inner) => inner.get("name")?.as_str(),
        _ => None,
    });
    named.is_some_and(|s| CLOSED_STATUSES.contains(&s.trim().to_lowercase().as_str()))
        || CLOSED_FLAGS
            .iter()
            .any(|k| map.get(*k) == Some(&Value::Bool(true)))
}

pub(crate) fn draft(
    connector_id: &str,
    source_kind: &str,
    source_label: &str,
    external_id: String,
    external_url: Option<&str>,
    text_md: String,
    secrets: &[String],
) -> ExternalPullDraft {
    ExternalPullDraft {
        connector_id: connector_id.to_string(),
        source_kind: source_kind.to_string(),
        source_label: source_label.to_string(),
        note_name: None,
        external_id,
        external_url: external_url
            .filter(|u| !u.trim().is_empty())
            .and_then(|u| sanitize_reply_url(u, secrets))
            .filter(|clean| !clean.contains("<redacted>") && !clean.contains("<redacted-url>")),
        text_md,
        detail: None,
        minutes: None,
        due_date: None,
        status: ExternalLinkState::New,
        linked_week_start: None,
        linked_day_key: None,
        linked_done: false,
    }
}

/// URLs and echoed launch credentials are scrubbed before the length cut so none leaks truncated.
pub(crate) fn one_line(raw: &str, secrets: &[String]) -> String {
    scrub_reply_text(raw, secrets)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect()
}

/// Source IDs are kept when credential-free; otherwise fall back to a scrubbed content hash.
pub(crate) fn external_id(
    source_id: Option<String>,
    text_md: &str,
    url: Option<&str>,
    secrets: &[String],
) -> String {
    source_id
        .map(|id| scrub_reply_text(id.trim(), secrets))
        // Rejected URLs or redacted credentials collapse distinct IDs or risk leakage; hash instead.
        .filter(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        .filter(|id| {
            !id.contains("<redacted>")
                && !id.contains("<redacted-url>")
                && !contains_launch_secret(id, secrets)
        })
        .unwrap_or_else(|| {
            let seed = format!("{}\n{}", text_md.to_lowercase(), url.unwrap_or(""));
            format!("hash:{}", stable_id(&seed).trim_start_matches("wm-"))
        })
}

pub(super) struct Pulled<'a> {
    pub(super) connector_id: &'a str,
    pub(super) server_name: &'a str,
    pub(super) secrets: &'a [String],
    pub(super) drafts: Vec<ExternalPullDraft>,
    pub(super) truncated: bool,
}

impl Pulled<'_> {
    fn push(&mut self, source_id: Option<String>, title: &str, url: Option<&str>) {
        let text = one_line(title, self.secrets);
        if text.is_empty() {
            return;
        }
        if self.drafts.len() == MAX_EXTRACTED {
            self.truncated = true;
            return;
        }
        let mut item = draft(
            self.connector_id,
            "mcp",
            self.server_name,
            String::new(),
            url,
            text,
            self.secrets,
        );
        item.external_id = external_id(
            source_id,
            &item.text_md,
            item.external_url.as_deref(),
            self.secrets,
        );
        self.drafts.push(item);
    }

    fn object(&mut self, map: &Map<String, Value>) {
        let text = |keys: &[&str]| {
            keys.iter().find_map(|k| {
                map.get(*k)
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
        };
        let Some(title) = text(&["title", "name", "text", "summary", "subject"]) else {
            return;
        };
        if is_closed(map) {
            return;
        }
        let id = ["id", "external_id", "externalId", "key", "uid", "number"]
            .iter()
            .find_map(|k| match map.get(*k)? {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            });
        let url = text(&[
            "url",
            "html_url",
            "htmlUrl",
            "web_url",
            "webUrl",
            "permalink",
            "link",
        ]);
        let before = self.drafts.len();
        self.push(id, title, url);
        if self.drafts.len() > before
            && let Some(item) = self.drafts.last_mut()
        {
            item.minutes = ["minutes", "estimate_minutes", "estimateMinutes"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_i64))
                .filter(|m| (1..=1440).contains(m));
            item.due_date = text(&["due_date", "dueDate", "due"])
                .and_then(|raw| raw.get(..10))
                .filter(|date| parse_iso_date(date).is_ok())
                .map(str::to_string);
        }
    }

    fn json(&mut self, value: &Value, depth: u8) {
        match value {
            Value::Array(list) => {
                for entry in list {
                    match entry {
                        Value::Object(map) => self.object(map),
                        Value::String(title) => self.push(None, title, None),
                        _ => {}
                    }
                }
            }
            Value::Object(map) => {
                let nested = LIST_KEYS
                    .iter()
                    .find_map(|k| map.get(*k).filter(|v| v.is_array() || v.is_object()));
                match nested {
                    Some(inner) if depth < 3 => self.json(inner, depth + 1),
                    _ => self.object(map),
                }
            }
            _ => {}
        }
    }

    /// Open checkboxes and bullets; checked boxes are skipped.
    fn markdown(&mut self, text: &str) {
        for line in text.lines().map(str::trim) {
            let Some(body) = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)) else {
                continue;
            };
            if ["[x]", "[X]", "[-]"].iter().any(|m| body.starts_with(m)) {
                continue;
            }
            // Before link splitting, which could strand a query string outside its URL.
            let body = scrub_reply_text(
                body.strip_prefix("[ ]").unwrap_or(body).trim(),
                self.secrets,
            );
            let link = body.split_once("](").and_then(|(head, tail)| {
                let (before, label) = head.split_once('[')?;
                let (url, after) = tail.split_once(')')?;
                Some((format!("{before}{label}{after}"), url))
            });
            let (title, url) = match &link {
                Some((title, url)) => (title.as_str(), Some(*url)),
                None => (
                    body.as_str(),
                    body.split_whitespace()
                        .find(|w| w.starts_with("https://") || w.starts_with("http://")),
                ),
            };
            let (title, minutes) = extract_trailing_duration(title);
            let before = self.drafts.len();
            self.push(None, &title, url);
            if self.drafts.len() > before
                && let Some(item) = self.drafts.last_mut()
            {
                item.minutes = minutes;
            }
        }
    }

    pub(super) fn tool_result(&mut self, result: &Value) {
        let blocks = result["content"].as_array().into_iter().flatten();
        for text in blocks
            .filter(|b| b["type"].as_str() == Some("text"))
            .filter_map(|b| b["text"].as_str())
        {
            let trimmed = text.trim();
            let unfenced = trimmed
                .strip_prefix("```")
                .and_then(|rest| rest.split_once('\n'))
                .and_then(|(_, body)| body.rsplit_once("```"))
                .map_or(trimmed, |(body, _)| body.trim());
            match serde_json::from_str::<Value>(unfenced) {
                Ok(value) => self.json(&value, 0),
                Err(_) => self.markdown(text),
            }
        }
        if self.drafts.is_empty() {
            self.json(&result["structuredContent"], 0);
        }
        let mut seen = HashSet::new();
        self.drafts.retain(|d| seen.insert(d.external_id.clone()));
    }
}
