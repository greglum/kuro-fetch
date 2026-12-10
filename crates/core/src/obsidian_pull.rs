use serde::{Deserialize, Serialize};

use crate::{CoreError, Store, WorkbackTaskInput};

pub const OBSIDIAN_NOTE_SCAN_LIMIT: i64 = 2_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianTaskCandidate {
    pub external_id: String,
    pub rel_path: String,
    pub note_name: String,
    pub text_md: String,
    pub minutes: Option<i64>,
    pub due_date: Option<String>,
    pub external_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianScanResult {
    pub connector_id: String,
    pub vault_name: String,
    pub candidates: Vec<ObsidianTaskCandidate>,
    pub scanned_files: i64,
    pub note_limit: i64,
    pub skipped_symlinks: i64,
    pub truncated: bool,
}

impl Store {
    pub fn scan_obsidian_tasks(
        &self,
        vault_dir_override: Option<&str>,
    ) -> Result<ObsidianScanResult, CoreError> {
        #[cfg(unix)]
        return self.scan_vault_tasks(vault_dir_override);
        #[cfg(not(unix))]
        {
            let _ = vault_dir_override;
            Err(CoreError::Validation(
                "Obsidian vault reads require Unix".into(),
            ))
        }
    }

    pub fn scan_obsidian_outline(
        &self,
        rel_path: &str,
        vault_dir_override: Option<&str>,
    ) -> Result<Vec<WorkbackTaskInput>, CoreError> {
        #[cfg(unix)]
        return self.scan_vault_outline(rel_path, vault_dir_override);
        #[cfg(not(unix))]
        {
            let _ = (rel_path, vault_dir_override);
            Err(CoreError::Validation(
                "Obsidian vault reads require Unix".into(),
            ))
        }
    }
}

#[cfg(unix)]
mod markdown {
    use std::collections::HashMap;
    use std::fmt::Write;
    use std::path::Path;

    use crate::export::SUMMARY_END_SENTINEL;
    use crate::obsidian_fs::Vault;
    use crate::sanitize_external_url;
    use crate::week_math::{extract_trailing_duration, parse_iso_date, stable_id};

    use super::{
        CoreError, OBSIDIAN_NOTE_SCAN_LIMIT, ObsidianScanResult, ObsidianTaskCandidate, Store,
        WorkbackTaskInput,
    };

    const MAX_TASKS: usize = 500;

    fn frontmatter(markdown: &str) -> (&str, bool) {
        let markdown = markdown.trim_start_matches('\u{feff}');
        let Some((first, rest)) = markdown.split_once('\n') else {
            return (markdown, false);
        };
        if first.trim_end() != "---" {
            return (markdown, false);
        }
        let mut generated = false;
        let mut remaining = rest;
        for line in rest.split_inclusive('\n') {
            remaining = &remaining[line.len()..];
            if line.trim() == "---" {
                return (remaining, generated);
            }
            if let Some((key, value)) = line.split_once(':') {
                let value = value
                    .trim()
                    .split(" #")
                    .next()
                    .unwrap_or("")
                    .trim_matches(['\'', '"']);
                generated |= matches!(
                    (key.trim_end(), value),
                    ("source", "kuro-fetch" | "weekmark") | ("generated_summary", "true")
                );
            }
        }
        (markdown, false)
    }

    fn human_lines(markdown: &str) -> Vec<&str> {
        let (body, generated) = frontmatter(markdown);
        let mut lines = Vec::new();
        let mut fence = None;
        let mut found_sentinel = false;
        for line in body.lines().map(str::trim) {
            if (generated || fence.is_none())
                && matches!(line, SUMMARY_END_SENTINEL | "<!-- weekmark:summary:end -->")
            {
                lines.clear();
                fence = None;
                found_sentinel = true;
                continue;
            }
            if let Some((marker, length)) = fence {
                let run = line.bytes().take_while(|&b| b == marker).count();
                if run >= length && line[run..].trim().is_empty() {
                    fence = None;
                }
                continue;
            }
            if let Some(marker @ (b'`' | b'~')) = line.bytes().next() {
                let run = line.bytes().take_while(|&b| b == marker).count();
                if run >= 3 {
                    fence = Some((marker, run));
                    continue;
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
        if generated && !found_sentinel {
            lines.clear();
        }
        lines
    }

    fn open_checkbox(line: &str) -> Option<&str> {
        line.strip_prefix("- [ ] ")
            .or_else(|| line.strip_prefix("* [ ] "))
    }

    fn heading(line: &str) -> Option<&str> {
        let level = line.bytes().take_while(|&b| b == b'#').count();
        if !(1..=6).contains(&level) {
            return None;
        }
        let title = line[level..].strip_prefix(char::is_whitespace)?.trim();
        let trimmed = title.trim_end_matches('#');
        Some(if trimmed.ends_with(char::is_whitespace) {
            trimmed.trim_end()
        } else {
            title
        })
    }

    fn join_stripped(before: &str, after: &str) -> String {
        let left = before.trim_end();
        let right = after.trim_start();
        match (left.is_empty(), right.is_empty()) {
            (true, true) => String::new(),
            (false, true) => left.to_owned(),
            (true, false) => right.to_owned(),
            (false, false) => format!("{left} {right}"),
        }
    }

    fn extract_emoji_due_date(body: &str) -> Option<(String, String)> {
        for (idx, mark) in body.match_indices('📅') {
            let rest = body[idx + mark.len()..].trim_start();
            let Some(date) = rest.get(..10) else {
                continue;
            };
            if parse_iso_date(date).is_err() {
                continue;
            }
            let tail = &rest[10..];
            if tail
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace() && !matches!(c, ']' | ')' | ',' | ';'))
            {
                continue;
            }
            return Some((join_stripped(&body[..idx], tail), date.to_owned()));
        }
        None
    }

    fn extract_field_due_date(body: &str) -> Option<(String, String)> {
        let bytes = body.as_bytes();
        let mut idx = 0;
        while idx + 4 <= bytes.len() {
            if !body.is_char_boundary(idx) {
                idx += 1;
                continue;
            }
            if !bytes[idx..idx + 4].eq_ignore_ascii_case(b"due:") {
                idx += 1;
                continue;
            }
            let prev = body[..idx].chars().next_back();
            let (remove_start, expected_close) = match prev {
                None => (idx, None),
                Some(c) if c.is_whitespace() => (idx, None),
                Some('[') => (idx - 1, Some(']')),
                Some('(') => (idx - 1, Some(')')),
                Some(_) => {
                    idx += 4;
                    continue;
                }
            };
            let mut after_colon = &body[idx + 4..];
            if let Some(stripped) = after_colon.strip_prefix(':') {
                after_colon = stripped;
            }
            let rest = after_colon.trim_start_matches([' ', '\t']);
            let Some(date) = rest.get(..10) else {
                idx += 4;
                continue;
            };
            if parse_iso_date(date).is_err() {
                idx += 4;
                continue;
            }
            let after_date = &rest[10..];
            let tail = if let Some(close) = expected_close {
                let after_ws = after_date.trim_start_matches([' ', '\t']);
                let Some(stripped) = after_ws.strip_prefix(close) else {
                    idx += 4;
                    continue;
                };
                stripped
            } else {
                if after_date
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | ')' | ']'))
                {
                    idx += 4;
                    continue;
                }
                after_date
            };
            return Some((join_stripped(&body[..remove_start], tail), date.to_owned()));
        }
        None
    }

    fn task_parts(raw: &str) -> (String, Option<&str>, Option<i64>, Option<String>) {
        let raw = raw.trim();
        let (body, anchor) = raw
            .rsplit_once(char::is_whitespace)
            .or_else(|| raw.starts_with('^').then_some(("", raw)))
            .and_then(|(text, tail)| {
                let id = tail.strip_prefix('^')?;
                (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                    .then_some((text, Some(id)))
            })
            .unwrap_or((raw, None));

        let (text, due_date) =
            match extract_emoji_due_date(body).or_else(|| extract_field_due_date(body)) {
                Some((cleaned, date)) => (cleaned, Some(date)),
                None => (body.to_owned(), None),
            };
        let (text, minutes) = extract_trailing_duration(&text);
        (text, anchor, minutes, due_date)
    }

    fn encode(value: &str) -> String {
        let mut encoded = String::new();
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                encoded.push(char::from(byte));
            } else {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
        encoded
    }

    impl Store {
        fn open_obsidian_vault(&self, override_dir: Option<&str>) -> Result<Vault, CoreError> {
            let configured;
            let root = match override_dir {
                Some(path) => Some(path),
                None => {
                    configured = self.read_settings()?.obsidian_dir;
                    configured.as_deref()
                }
            };
            let root = root.filter(|root| !root.trim().is_empty()).ok_or_else(|| {
                CoreError::Validation("Choose your Obsidian vault to bring in open tasks".into())
            })?;
            Vault::open(Path::new(root))
        }

        pub(super) fn scan_vault_tasks(
            &self,
            vault_dir_override: Option<&str>,
        ) -> Result<ObsidianScanResult, CoreError> {
            let vault = self.open_obsidian_vault(vault_dir_override)?;
            let scan = vault.scan_markdown()?;
            let vault_name = vault.name();
            let vault_query = encode(&vault_name);
            let mut result = ObsidianScanResult {
                connector_id: vault.resolve_obsidian_connector_id()?,
                vault_name,
                candidates: Vec::new(),
                scanned_files: scan.scanned_files,
                note_limit: OBSIDIAN_NOTE_SCAN_LIMIT,
                skipped_symlinks: scan.skipped_symlinks,
                truncated: scan.truncated,
            };
            for (path, markdown) in scan.files {
                let Some(rel_path) = path.to_str() else {
                    result.truncated = true;
                    continue;
                };
                let note_name = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or(rel_path)
                    .to_owned();
                let file_query = encode(&path.with_extension("").to_string_lossy());
                let mut occurrences = HashMap::new();
                for raw in human_lines(&markdown).into_iter().filter_map(open_checkbox) {
                    let (text_md, anchor, minutes, due_date) = task_parts(raw);
                    if text_md.is_empty() {
                        continue;
                    }
                    if result.candidates.len() == MAX_TASKS {
                        result.truncated = true;
                        return Ok(result);
                    }
                    let base_id = if let Some(anchor) = anchor {
                        format!("block:{rel_path}#^{anchor}")
                    } else {
                        let normalized = text_md
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .to_lowercase();
                        let hash = stable_id(&normalized);
                        format!("task:{rel_path}#{}", hash.trim_start_matches("wm-"))
                    };
                    let occurrence = occurrences.entry(base_id.clone()).or_insert(0);
                    let external_id = if anchor.is_some() && *occurrence == 0 {
                        base_id
                    } else {
                        format!("{base_id}:{occurrence}")
                    };
                    *occurrence += 1;
                    let fragment = anchor.map_or_else(String::new, |id| format!("%23%5E{id}"));
                    let url =
                        format!("obsidian://open?vault={vault_query}&file={file_query}{fragment}");
                    let Ok(external_url) = sanitize_external_url(&url) else {
                        result.truncated = true;
                        continue;
                    };
                    result.candidates.push(ObsidianTaskCandidate {
                        external_id,
                        rel_path: rel_path.to_owned(),
                        note_name: note_name.clone(),
                        text_md,
                        minutes,
                        due_date,
                        external_url,
                    });
                }
            }
            Ok(result)
        }

        pub(super) fn scan_vault_outline(
            &self,
            rel_path: &str,
            vault_dir_override: Option<&str>,
        ) -> Result<Vec<WorkbackTaskInput>, CoreError> {
            let markdown = self
                .open_obsidian_vault(vault_dir_override)?
                .read_confined_markdown_file(rel_path)?;
            Ok(human_lines(&markdown)
                .into_iter()
                .filter_map(|line| open_checkbox(line).or_else(|| heading(line)))
                .map(task_parts)
                .filter(|(name, _, _, _)| !name.is_empty())
                .take(MAX_TASKS)
                .enumerate()
                .map(|(index, (name, _, minutes, _))| WorkbackTaskInput {
                    id: stable_id(&format!("obsidian-outline:{rel_path}:{index}")),
                    name,
                    estimate_hours: minutes.map_or(1, |m| (m + 59) / 60),
                    depends_on: Vec::new(),
                })
                .collect())
        }
    }
}
