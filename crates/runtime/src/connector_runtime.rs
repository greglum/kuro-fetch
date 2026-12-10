//! Connector DTOs and the normalization of Obsidian scans and MCP tool output into bounded,
//! status-enriched pull drafts.

use kuro_fetch_core::{DayKey, ExternalLinkState, Store};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

use crate::ai_process::RunTicket;
use crate::ai_providers::home_dir;
use crate::mcp_client::{ToolCall, parse_arguments, run_session};
use crate::mcp_discovery::resolve_launch_spec;
use crate::mcp_discovery::scrub::scrub_urls;
use crate::{KuroRuntime, RuntimeError};

#[path = "connector_extract.rs"]
pub(crate) mod extract;

use extract::{Pulled, draft};

const MAX_DRAFTS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpToolSafety {
    VerifiedReadOnly,
    ReadHeuristic,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolSummary {
    pub name: String,
    pub description: String,
    pub safety: McpToolSafety,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpInspectResult {
    pub connector_id: String,
    pub server_name: String,
    pub tools: Vec<McpToolSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPullDraft {
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub note_name: Option<String>,
    pub external_id: String,
    pub external_url: Option<String>,
    pub text_md: String,
    /// Short plain-text context such as an issue key and status ("ENG-12 · In Progress").
    pub detail: Option<String>,
    pub minutes: Option<i64>,
    pub due_date: Option<String>,
    pub status: ExternalLinkState,
    pub linked_week_start: Option<String>,
    pub linked_day_key: Option<DayKey>,
    pub linked_done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianPullResult {
    pub connector_id: String,
    pub vault_name: String,
    pub drafts: Vec<ExternalPullDraft>,
    pub scanned_files: i64,
    pub note_limit: i64,
    pub skipped_symlinks: i64,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpPullResult {
    pub connector_id: String,
    pub server_name: String,
    pub tool_name: String,
    pub drafts: Vec<ExternalPullDraft>,
    pub truncated: bool,
}

impl KuroRuntime {
    pub(crate) fn connector_ticket(&self, seq: u64) -> Result<RunTicket, RuntimeError> {
        let ticket = RunTicket {
            process_state: Arc::clone(&self.connector_process_state),
            run_seq: Arc::clone(&self.connector_run_seq),
            shutting_down: Arc::clone(&self.ai_shutting_down),
            seq,
        };
        ticket.check()?;
        Ok(ticket)
    }

    /// Adds link status, then keeps the importable drafts first when over the cap.
    pub(crate) fn finish_drafts(
        &self,
        connector_id: &str,
        drafts: &mut Vec<ExternalPullDraft>,
        truncated: &mut bool,
    ) -> Result<(), RuntimeError> {
        let ids: Vec<String> = drafts.iter().map(|d| d.external_id.clone()).collect();
        let statuses = self.with_store(|s| s.lookup_external_link_statuses(connector_id, &ids))?;
        for (item, status) in drafts.iter_mut().zip(statuses) {
            item.status = status.state;
            item.linked_week_start = status.week_start;
            item.linked_day_key = status.day_key;
            item.linked_done = status.done;
        }
        if drafts.len() > MAX_DRAFTS {
            drafts.sort_by_key(|d| {
                matches!(
                    d.status,
                    ExternalLinkState::Active | ExternalLinkState::UserDeleted
                )
            });
            drafts.truncate(MAX_DRAFTS);
            *truncated = true;
        }
        Ok(())
    }

    /// A throwaway store runs the vault walk, so file I/O never holds the database mutex.
    pub(crate) fn vault_scanner(
        &self,
        vault_dir_override: Option<&str>,
    ) -> Result<(Store, Option<String>), RuntimeError> {
        let dir = match vault_dir_override {
            Some(dir) => Some(dir.to_string()),
            None => self.with_store(|s| s.read_settings())?.obsidian_dir,
        };
        Ok((Store::open_in_memory()?, dir))
    }

    pub fn scan_obsidian_drafts(
        &self,
        vault_dir_override: Option<&str>,
    ) -> Result<ObsidianPullResult, RuntimeError> {
        let (scanner, dir) = self.vault_scanner(vault_dir_override)?;
        let scan = scanner.scan_obsidian_tasks(dir.as_deref())?;
        let mut drafts: Vec<ExternalPullDraft> = scan
            .candidates
            .into_iter()
            .map(|c| ExternalPullDraft {
                note_name: Some(c.note_name),
                minutes: c.minutes,
                due_date: c.due_date,
                ..draft(
                    &scan.connector_id,
                    "obsidian",
                    &scan.vault_name,
                    c.external_id,
                    Some(&c.external_url),
                    scrub_urls(&c.text_md),
                    &[],
                )
            })
            .collect();
        let mut truncated = scan.truncated;
        self.finish_drafts(&scan.connector_id, &mut drafts, &mut truncated)?;
        Ok(ObsidianPullResult {
            connector_id: scan.connector_id,
            vault_name: scan.vault_name,
            drafts,
            scanned_files: scan.scanned_files,
            note_limit: scan.note_limit,
            skipped_symlinks: scan.skipped_symlinks,
            truncated,
        })
    }

    pub fn inspect_mcp_server_tools(
        &self,
        ticket_seq: u64,
        source_client: &str,
        server_name: &str,
        expected_fingerprint: &str,
    ) -> Result<McpInspectResult, RuntimeError> {
        self.inspect_mcp_server_tools_from_home(
            &user_home()?,
            ticket_seq,
            source_client,
            server_name,
            expected_fingerprint,
        )
    }

    /// Same as `inspect_mcp_server_tools`, reading configs under an explicit home directory.
    pub fn inspect_mcp_server_tools_from_home(
        &self,
        home: &Path,
        ticket_seq: u64,
        source_client: &str,
        server_name: &str,
        expected_fingerprint: &str,
    ) -> Result<McpInspectResult, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let (connector_id, spec) =
            resolve_launch_spec(home, source_client, server_name, expected_fingerprint)?;
        let session = run_session(spec, &ticket, None)?;
        ticket.check()?;
        Ok(McpInspectResult {
            connector_id,
            server_name: server_name.to_string(),
            tools: session.tools,
        })
    }

    pub fn pull_mcp_server_tool(
        &self,
        ticket_seq: u64,
        source_client: &str,
        server_name: &str,
        expected_fingerprint: &str,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<McpPullResult, RuntimeError> {
        self.pull_mcp_server_tool_from_home(
            &user_home()?,
            ticket_seq,
            source_client,
            server_name,
            expected_fingerprint,
            tool_name,
            arguments_json,
        )
    }

    /// Same as `pull_mcp_server_tool`, reading configs under an explicit home directory.
    #[allow(clippy::too_many_arguments)]
    pub fn pull_mcp_server_tool_from_home(
        &self,
        home: &Path,
        ticket_seq: u64,
        source_client: &str,
        server_name: &str,
        expected_fingerprint: &str,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<McpPullResult, RuntimeError> {
        let ticket = self.connector_ticket(ticket_seq)?;
        let call = ToolCall {
            name: tool_name.to_string(),
            arguments: parse_arguments(arguments_json)?,
        };
        let (connector_id, spec) =
            resolve_launch_spec(home, source_client, server_name, expected_fingerprint)?;
        let session = run_session(spec, &ticket, Some(call))?;
        let mut pulled = Pulled {
            connector_id: &connector_id,
            server_name,
            secrets: &session.secrets,
            drafts: Vec::new(),
            truncated: false,
        };
        if let Some(result) = &session.call_result {
            pulled.tool_result(result);
        }
        let Pulled {
            mut drafts,
            mut truncated,
            ..
        } = pulled;
        drop(session);
        self.finish_drafts(&connector_id, &mut drafts, &mut truncated)?;
        ticket.check()?;
        Ok(McpPullResult {
            connector_id,
            server_name: server_name.to_string(),
            tool_name: tool_name.to_string(),
            drafts,
            truncated,
        })
    }
}

fn user_home() -> Result<std::path::PathBuf, RuntimeError> {
    home_dir().ok_or_else(|| RuntimeError::Validation("HOME is not set".into()))
}
