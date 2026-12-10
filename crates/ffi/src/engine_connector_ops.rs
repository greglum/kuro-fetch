use kuro_fetch_core::{CoreError, ExternalContextSnippet, ExternalImportItem};
use kuro_fetch_runtime::RuntimeError;

use crate::FfiExportResult;
use crate::KuroEngine;
use crate::types_connectors::{
    FfiDiscoveredMcpServer, FfiExternalContextSnippet, FfiExternalImportItem,
    FfiExternalImportResult, FfiExternalLink, FfiMcpInspectResult, FfiMcpPullResult,
    FfiObsidianPullResult,
};
use crate::types_core::KuroFfiError;
use crate::types_plan::{FfiPlanProposalView, FfiWorkbackTaskInput};

fn plain_obsidian_ffi_error(err: RuntimeError) -> KuroFfiError {
    match err {
        RuntimeError::Core(CoreError::Validation(message)) => KuroFfiError::Validation { message },
        RuntimeError::Core(CoreError::NotFound(message)) => KuroFfiError::NotFound { message },
        RuntimeError::Core(CoreError::Io(message)) => KuroFfiError::Io { message },
        other => KuroFfiError::from(other),
    }
}

#[uniffi::export]
impl KuroEngine {
    pub fn discover_stdio_mcp_servers(&self) -> Vec<FfiDiscoveredMcpServer> {
        self.runtime
            .discover_stdio_mcp_servers()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    pub fn reserve_connector_run(&self) -> Result<u64, KuroFfiError> {
        self.runtime.reserve_connector_run().map_err(Into::into)
    }

    pub fn cancel_connector_run(&self) {
        self.runtime.cancel_connector_run();
    }

    pub fn inspect_mcp_server_tools(
        &self,
        ticket_seq: u64,
        source_client: String,
        server_name: String,
        expected_connector_id: String,
    ) -> Result<FfiMcpInspectResult, KuroFfiError> {
        self.runtime
            .inspect_mcp_server_tools(
                ticket_seq,
                &source_client,
                &server_name,
                &expected_connector_id,
            )
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn pull_mcp_server_tool(
        &self,
        ticket_seq: u64,
        source_client: String,
        server_name: String,
        expected_connector_id: String,
        tool_name: String,
        arguments_json: String,
    ) -> Result<FfiMcpPullResult, KuroFfiError> {
        self.runtime
            .pull_mcp_server_tool(
                ticket_seq,
                &source_client,
                &server_name,
                &expected_connector_id,
                &tool_name,
                &arguments_json,
            )
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn scan_obsidian_drafts(
        &self,
        vault_dir_override: Option<String>,
    ) -> Result<FfiObsidianPullResult, KuroFfiError> {
        self.runtime
            .scan_obsidian_drafts(vault_dir_override.as_deref())
            .map(Into::into)
            .map_err(plain_obsidian_ffi_error)
    }

    pub fn scan_obsidian_outline(
        &self,
        rel_path: String,
        vault_dir_override: Option<String>,
    ) -> Result<Vec<FfiWorkbackTaskInput>, KuroFfiError> {
        let tasks = self
            .runtime
            .scan_obsidian_outline(&rel_path, vault_dir_override.as_deref())
            .map_err(plain_obsidian_ffi_error)?;
        Ok(tasks
            .into_iter()
            .map(|t| FfiWorkbackTaskInput {
                id: t.id,
                name: t.name,
                estimate_hours: t.estimate_hours,
                depends_on: t.depends_on,
            })
            .collect())
    }

    pub fn export_week_to_obsidian(
        &self,
        week_start: String,
    ) -> Result<FfiExportResult, KuroFfiError> {
        self.runtime
            .with_store_mut(|s| s.export_week_to_obsidian(&week_start))
            .map(Into::into)
            .map_err(plain_obsidian_ffi_error)
    }

    pub fn import_external_items(
        &self,
        week_start: String,
        label: String,
        actor: String,
        items: Vec<FfiExternalImportItem>,
    ) -> Result<FfiExternalImportResult, KuroFfiError> {
        let core_items: Vec<ExternalImportItem> = items.into_iter().map(Into::into).collect();
        self.runtime
            .import_external_items(&week_start, &label, &actor, &core_items)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn list_external_links_for_week(
        &self,
        week_start: String,
    ) -> Result<Vec<FfiExternalLink>, KuroFfiError> {
        self.runtime
            .list_external_links_for_week(&week_start)
            .map(|v| v.into_iter().map(Into::into).collect())
            .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_ai_plan_with_context(
        &self,
        ticket_seq: u64,
        week_start: String,
        provider: String,
        model: Option<String>,
        preset: String,
        user_prompt: String,
        external_context: Vec<FfiExternalContextSnippet>,
    ) -> Result<FfiPlanProposalView, KuroFfiError> {
        let snippets: Vec<ExternalContextSnippet> =
            external_context.into_iter().map(Into::into).collect();
        self.runtime
            .run_ai_plan_with_context(
                ticket_seq,
                week_start,
                provider,
                model,
                preset,
                user_prompt,
                snippets,
            )
            .map(Into::into)
            .map_err(Into::into)
    }
}
