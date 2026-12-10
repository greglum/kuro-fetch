use kuro_fetch_core::{
    ExternalContextSnippet, ExternalImportItem, ExternalImportResult, ExternalLink,
    ExternalLinkState,
};
use kuro_fetch_runtime::{
    DiscoveredMcpServer, ExternalPullDraft, McpInspectResult, McpPullResult, McpToolSafety,
    McpToolSummary, ObsidianPullResult,
};

use crate::types_core::FfiDayKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiExternalLinkState {
    New,
    Active,
    UserDeleted,
    Undone,
}

impl From<ExternalLinkState> for FfiExternalLinkState {
    fn from(s: ExternalLinkState) -> Self {
        match s {
            ExternalLinkState::New => Self::New,
            ExternalLinkState::Active => Self::Active,
            ExternalLinkState::UserDeleted => Self::UserDeleted,
            ExternalLinkState::Undone => Self::Undone,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalLink {
    pub id: String,
    pub block_id: String,
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub external_id: String,
    pub external_url: Option<String>,
    pub synced_at: String,
    pub updated_at: String,
}

impl From<ExternalLink> for FfiExternalLink {
    fn from(l: ExternalLink) -> Self {
        Self {
            id: l.id,
            block_id: l.block_id,
            connector_id: l.connector_id,
            source_kind: l.source_kind,
            source_label: l.source_label,
            external_id: l.external_id,
            external_url: l.external_url,
            synced_at: l.synced_at,
            updated_at: l.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalImportItem {
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub external_id: String,
    pub external_url: Option<String>,
    pub text_md: String,
    pub target_day: FfiDayKey,
    pub target_backlog: bool,
    pub minutes: Option<i64>,
    pub due_date: Option<String>,
    pub goal_id: Option<String>,
    pub force_revive: bool,
}

impl From<FfiExternalImportItem> for ExternalImportItem {
    fn from(i: FfiExternalImportItem) -> Self {
        Self {
            connector_id: i.connector_id,
            source_kind: i.source_kind,
            source_label: i.source_label,
            external_id: i.external_id,
            external_url: i.external_url,
            text_md: i.text_md,
            target_day: i.target_day.into(),
            target_backlog: i.target_backlog,
            minutes: i.minutes,
            due_date: i.due_date,
            goal_id: i.goal_id,
            force_revive: i.force_revive,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalImportResult {
    pub added: i64,
    pub updated: i64,
    pub revived: i64,
    pub skipped_existing: i64,
    pub skipped_tombstoned: i64,
    pub created_block_ids: Vec<String>,
    pub undo_label: String,
}

impl From<ExternalImportResult> for FfiExternalImportResult {
    fn from(r: ExternalImportResult) -> Self {
        Self {
            added: r.added,
            updated: r.updated,
            revived: r.revived,
            skipped_existing: r.skipped_existing,
            skipped_tombstoned: r.skipped_tombstoned,
            created_block_ids: r.created_block_ids,
            undo_label: r.undo_label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalContextSnippet {
    pub source_label: String,
    pub title: String,
    pub body: String,
}

impl From<FfiExternalContextSnippet> for ExternalContextSnippet {
    fn from(s: FfiExternalContextSnippet) -> Self {
        Self {
            source_label: s.source_label,
            title: s.title,
            body: s.body,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiscoveredMcpServer {
    pub connector_id: String,
    pub config_fingerprint: String,
    pub server_name: String,
    pub source_client: String,
    pub command_display: String,
    pub env_key_names: Vec<String>,
    pub has_secret_env: bool,
}

impl From<DiscoveredMcpServer> for FfiDiscoveredMcpServer {
    fn from(s: DiscoveredMcpServer) -> Self {
        Self {
            connector_id: s.connector_id,
            config_fingerprint: s.config_fingerprint,
            server_name: s.server_name,
            source_client: s.source_client,
            command_display: s.command_display,
            env_key_names: s.env_key_names,
            has_secret_env: s.has_secret_env,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMcpToolSafety {
    VerifiedReadOnly,
    ReadHeuristic,
    Blocked,
}

impl From<McpToolSafety> for FfiMcpToolSafety {
    fn from(s: McpToolSafety) -> Self {
        match s {
            McpToolSafety::VerifiedReadOnly => Self::VerifiedReadOnly,
            McpToolSafety::ReadHeuristic => Self::ReadHeuristic,
            McpToolSafety::Blocked => Self::Blocked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpToolSummary {
    pub name: String,
    pub description: String,
    pub safety: FfiMcpToolSafety,
}

impl From<McpToolSummary> for FfiMcpToolSummary {
    fn from(t: McpToolSummary) -> Self {
        Self {
            name: t.name,
            description: t.description,
            safety: t.safety.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpInspectResult {
    pub connector_id: String,
    pub server_name: String,
    pub tools: Vec<FfiMcpToolSummary>,
}

impl From<McpInspectResult> for FfiMcpInspectResult {
    fn from(r: McpInspectResult) -> Self {
        Self {
            connector_id: r.connector_id,
            server_name: r.server_name,
            tools: r.tools.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExternalPullDraft {
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub note_name: Option<String>,
    pub external_id: String,
    pub external_url: Option<String>,
    pub text_md: String,
    pub detail: Option<String>,
    pub minutes: Option<i64>,
    pub due_date: Option<String>,
    pub status: FfiExternalLinkState,
    pub linked_week_start: Option<String>,
    pub linked_day_key: Option<FfiDayKey>,
    pub linked_done: bool,
}

impl From<ExternalPullDraft> for FfiExternalPullDraft {
    fn from(d: ExternalPullDraft) -> Self {
        Self {
            connector_id: d.connector_id,
            source_kind: d.source_kind,
            source_label: d.source_label,
            note_name: d.note_name,
            external_id: d.external_id,
            external_url: d.external_url,
            text_md: d.text_md,
            detail: d.detail,
            minutes: d.minutes,
            due_date: d.due_date,
            status: d.status.into(),
            linked_week_start: d.linked_week_start,
            linked_day_key: d.linked_day_key.map(Into::into),
            linked_done: d.linked_done,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiObsidianPullResult {
    pub connector_id: String,
    pub vault_name: String,
    pub drafts: Vec<FfiExternalPullDraft>,
    pub scanned_files: i64,
    pub note_limit: i64,
    pub skipped_symlinks: i64,
    pub truncated: bool,
}

impl From<ObsidianPullResult> for FfiObsidianPullResult {
    fn from(r: ObsidianPullResult) -> Self {
        Self {
            connector_id: r.connector_id,
            vault_name: r.vault_name,
            drafts: r.drafts.into_iter().map(Into::into).collect(),
            scanned_files: r.scanned_files,
            note_limit: r.note_limit,
            skipped_symlinks: r.skipped_symlinks,
            truncated: r.truncated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpPullResult {
    pub connector_id: String,
    pub server_name: String,
    pub tool_name: String,
    pub drafts: Vec<FfiExternalPullDraft>,
    pub truncated: bool,
}

impl From<McpPullResult> for FfiMcpPullResult {
    fn from(r: McpPullResult) -> Self {
        Self {
            connector_id: r.connector_id,
            server_name: r.server_name,
            tool_name: r.tool_name,
            drafts: r.drafts.into_iter().map(Into::into).collect(),
            truncated: r.truncated,
        }
    }
}
