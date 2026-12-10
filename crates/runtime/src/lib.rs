pub mod ai_planner;
pub(crate) mod ai_planner_cli;
pub mod ai_process;
#[cfg(target_os = "macos")]
pub(crate) mod ai_process_probe;
pub mod ai_prompt;
pub mod ai_providers;
pub mod ai_validate;
pub mod backup_ops;
pub mod connector_runtime;
pub mod external;
pub(crate) mod mcp_client;
pub mod mcp_connect;
pub mod mcp_discovery;
pub mod mcp_probe;
pub mod ollama_http;
pub mod remote_connectors;
pub(crate) mod remote_discovery;
pub(crate) mod remote_http;
pub(crate) mod remote_loopback;
pub(crate) mod remote_mcp;
pub(crate) mod remote_notion;
pub(crate) mod remote_oauth;
pub(crate) mod remote_presets;
pub(crate) mod remote_session;
pub(crate) mod remote_store;
#[cfg(test)]
mod remote_tests;
pub mod secret_vault;

use ai_process::AiProcessState;
use kuro_fetch_core::{
    BackupInfo, CoreError, ExternalContextSnippet, ExternalImportItem, ExternalImportResult,
    ExternalLink, Store, WorkbackTaskInput, resolve_default_db_path,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "macos")]
use std::sync::{MutexGuard, PoisonError};
use thiserror::Error;

pub use ai_providers::AiProviderStatus;
pub use ai_validate::{PlanProposalView, ProposalMutationView};
pub use connector_runtime::{
    ExternalPullDraft, McpInspectResult, McpPullResult, McpToolSafety, McpToolSummary,
    ObsidianPullResult,
};
pub use mcp_connect::{McpClientCommand, McpConnectInfo, PromptRecipe};
pub use mcp_discovery::{DiscoveredMcpServer, discover_stdio_mcp_servers_from_home};
pub use mcp_probe::McpProbeResult;
pub use remote_connectors::{
    RemoteConnectionState, RemoteConnectorStatus, RemoteDatabaseOption, RemoteDisconnectResult,
    RemoteRevokeOutcome,
};
pub use secret_vault::{MemoryVault, SecretVault};

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("{0}")]
    Core(#[from] CoreError),
    #[error("Cancelled AI plan request")]
    Cancelled,
    #[error("{0}")]
    Timeout(String),
    #[error("{0}")]
    Provider(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Poisoned(String),
}

/// Process groups owned by a run, from spawn through pipe cleanup, tagged with the address of
/// their `AiProcessState`. It lives outside that public struct, whose single `active_pid` slot
/// cannot hold overlapping runs. Lock order: the state mutex first, then this table.
#[cfg(target_os = "macos")]
static OWNED_GROUPS: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
fn owned_groups() -> MutexGuard<'static, Vec<(usize, u32)>> {
    OWNED_GROUPS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One registered group. Dropping it removes only this group; it locks the state, so the drop
/// must happen after the guard passed to `register` is released.
#[cfg(target_os = "macos")]
pub(crate) struct OwnedGroup {
    state: Arc<Mutex<AiProcessState>>,
    pid: u32,
}

#[cfg(target_os = "macos")]
impl OwnedGroup {
    /// `guard` is the locked `state`, so shutdown sees either no child or a registered one.
    pub(crate) fn register(
        guard: &mut AiProcessState,
        state: &Arc<Mutex<AiProcessState>>,
        pid: u32,
    ) -> Self {
        owned_groups().push((Arc::as_ptr(state) as usize, pid));
        guard.active_pid = Some(pid);
        Self {
            state: Arc::clone(state),
            pid,
        }
    }

    pub(crate) fn pids(state: &Arc<Mutex<AiProcessState>>) -> Vec<u32> {
        let key = Arc::as_ptr(state) as usize;
        let groups = owned_groups();
        groups.iter().filter(|g| g.0 == key).map(|g| g.1).collect()
    }

    /// Retires an unconfirmed registration on exit or after a bounded 5s `-KILL` reap window.
    pub(crate) fn retire_when_gone(self) {
        if ai_process::group_status(self.pid) != ai_process::GroupStatus::Alive {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("kuro-group-reaper".into())
            .spawn(move || {
                let owned = self;
                for _ in 0..50 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if ai_process::group_status(owned.pid) != ai_process::GroupStatus::Alive {
                        break;
                    }
                    ai_process::signal_group(owned.pid, "-KILL");
                }
            });
    }
}

#[cfg(target_os = "macos")]
impl Drop for OwnedGroup {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = (Arc::as_ptr(&self.state) as usize, self.pid);
        owned_groups().retain(|g| *g != entry);
        if guard.active_pid == Some(self.pid) {
            guard.active_pid = Self::pids(&self.state).pop();
        }
    }
}

pub struct KuroRuntime {
    pub(crate) store: Arc<Mutex<Store>>,
    pub(crate) db_path: Arc<PathBuf>,
    pub(crate) backup_dir: Arc<PathBuf>,
    pub(crate) ai_process_state: Arc<Mutex<AiProcessState>>,
    pub(crate) ai_run_seq: Arc<AtomicU64>,
    pub(crate) ai_shutting_down: Arc<AtomicBool>,
    /// Separate from the AI slot, so a connector run never cancels an Ask Kuro run.
    pub(crate) connector_process_state: Arc<Mutex<AiProcessState>>,
    pub(crate) connector_run_seq: Arc<AtomicU64>,
    pub(crate) remote: Arc<remote_store::RemoteState>,
}

impl KuroRuntime {
    pub fn open_default() -> Result<Self, RuntimeError> {
        let db_path = resolve_default_db_path()?;
        Self::open(&db_path)
    }

    pub fn open(db_path: &Path) -> Result<Self, RuntimeError> {
        let store = Store::open(db_path)?;
        let backup_dir = db_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("backups");
        Ok(Self::from_parts(store, db_path.to_path_buf(), backup_dir))
    }

    pub fn open_in_memory() -> Result<Self, RuntimeError> {
        let store = Store::open_in_memory()?;
        let backup_dir = std::env::temp_dir().join("kuro-fetch-in-memory-backups");
        Ok(Self::from_parts(
            store,
            PathBuf::from(":memory:"),
            backup_dir,
        ))
    }

    fn from_parts(store: Store, db_path: PathBuf, backup_dir: PathBuf) -> Self {
        // In-memory databases have no parent directory, so they get no cross-process lock.
        let remote_lock = db_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join("remote-connectors.lock"));
        Self {
            store: Arc::new(Mutex::new(store)),
            db_path: Arc::new(db_path),
            backup_dir: Arc::new(backup_dir),
            ai_process_state: Arc::new(Mutex::new(AiProcessState::default())),
            ai_run_seq: Arc::new(AtomicU64::new(0)),
            ai_shutting_down: Arc::new(AtomicBool::new(false)),
            connector_process_state: Arc::new(Mutex::new(AiProcessState::default())),
            connector_run_seq: Arc::new(AtomicU64::new(0)),
            remote: Arc::new(remote_store::RemoteState::new(remote_lock)),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn backup_dir(&self) -> &Path {
        &self.backup_dir
    }

    pub fn with_store<T>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, CoreError>,
    ) -> Result<T, RuntimeError> {
        let guard = self
            .store
            .lock()
            .map_err(|_| RuntimeError::Poisoned("database mutex poisoned".to_string()))?;
        f(&guard).map_err(RuntimeError::from)
    }

    pub fn with_store_mut<T>(
        &self,
        f: impl FnOnce(&mut Store) -> Result<T, CoreError>,
    ) -> Result<T, RuntimeError> {
        let mut guard = self
            .store
            .lock()
            .map_err(|_| RuntimeError::Poisoned("database mutex poisoned".to_string()))?;
        f(&mut guard).map_err(RuntimeError::from)
    }

    pub fn create_rotating_backup(&self, keep_days: usize) -> Result<BackupInfo, RuntimeError> {
        let dir = Arc::clone(&self.backup_dir);
        self.with_store(|s| s.create_rotating_backup(&dir, keep_days))
    }

    pub fn export_json_snapshot_to(&self, target_path: &Path) -> Result<BackupInfo, RuntimeError> {
        let json = self.with_store(|s| s.export_json_snapshot())?;
        external::write_json_snapshot_file(target_path, &json)
    }

    pub fn validate_external_url(url: &str) -> Result<String, RuntimeError> {
        external::validate_external_url(url)
    }

    pub fn detect_ai_providers(
        &self,
        ollama_url: Option<String>,
    ) -> Result<Vec<AiProviderStatus>, RuntimeError> {
        let saved_url = self.with_store(|s| s.read_settings())?.ai_ollama_url;
        ai_providers::detect_ai_providers_with_saved(saved_url, ollama_url)
    }

    pub fn get_mcp_connect_info(&self) -> McpConnectInfo {
        mcp_connect::build_mcp_connect_info(&self.db_path)
    }

    pub fn probe_mcp_server(&self) -> McpProbeResult {
        mcp_probe::probe_bundled_mcp_server()
    }

    pub fn reserve_ai_run(&self) -> Result<u64, RuntimeError> {
        if self.ai_shutting_down.load(Ordering::SeqCst) {
            return Err(RuntimeError::Cancelled);
        }
        let seq = self.ai_run_seq.fetch_add(1, Ordering::SeqCst) + 1;
        if self.ai_shutting_down.load(Ordering::SeqCst) {
            return Err(RuntimeError::Cancelled);
        }
        Ok(seq)
    }

    pub fn run_ai_plan(
        &self,
        week_start: String,
        provider: String,
        model: Option<String>,
        preset: String,
        user_prompt: String,
    ) -> Result<PlanProposalView, RuntimeError> {
        let ticket_seq = self.reserve_ai_run()?;
        self.run_ai_plan_with_ticket(ticket_seq, week_start, provider, model, preset, user_prompt)
    }

    pub fn run_ai_plan_with_ticket(
        &self,
        ticket_seq: u64,
        week_start: String,
        provider: String,
        model: Option<String>,
        preset: String,
        user_prompt: String,
    ) -> Result<PlanProposalView, RuntimeError> {
        ai_planner::run_ai_plan_with_ticket(
            self,
            ticket_seq,
            week_start,
            provider,
            model,
            preset,
            user_prompt,
        )
    }

    pub fn cancel_ai_plan(&self) {
        ai_process::cancel_active_runs(&self.ai_process_state, &self.ai_run_seq);
    }

    /// Stops Ask Kuro and connector runs.
    pub fn shutdown_ai(&self) {
        self.ai_run_seq.fetch_add(1, Ordering::SeqCst);
        self.connector_run_seq.fetch_add(1, Ordering::SeqCst);
        ai_process::shutdown_active_pid(&self.ai_process_state, &self.ai_shutting_down);
        ai_process::shutdown_active_pid(&self.connector_process_state, &self.ai_shutting_down);
    }

    pub fn apply_ai_plan(
        &self,
        week_start: String,
        provider: String,
        label: String,
        mutations: Vec<ProposalMutationView>,
    ) -> Result<kuro_fetch_core::ApplyPlanBatchResult, RuntimeError> {
        ai_planner::apply_ai_plan_sync(self, week_start, provider, label, mutations)
    }

    pub fn discover_stdio_mcp_servers(&self) -> Vec<DiscoveredMcpServer> {
        mcp_discovery::discover_stdio_mcp_servers()
    }

    pub fn reserve_connector_run(&self) -> Result<u64, RuntimeError> {
        if self.ai_shutting_down.load(Ordering::SeqCst) {
            return Err(RuntimeError::Cancelled);
        }
        Ok(self.connector_run_seq.fetch_add(1, Ordering::SeqCst) + 1)
    }

    pub fn cancel_connector_run(&self) {
        ai_process::cancel_active_runs(&self.connector_process_state, &self.connector_run_seq);
    }

    pub fn scan_obsidian_outline(
        &self,
        rel_path: &str,
        vault_dir_override: Option<&str>,
    ) -> Result<Vec<WorkbackTaskInput>, RuntimeError> {
        let (scanner, dir) = self.vault_scanner(vault_dir_override)?;
        Ok(scanner.scan_obsidian_outline(rel_path, dir.as_deref())?)
    }

    pub fn import_external_items(
        &self,
        week_start: &str,
        label: &str,
        actor: &str,
        items: &[ExternalImportItem],
    ) -> Result<ExternalImportResult, RuntimeError> {
        self.with_store_mut(|s| s.import_external_items(week_start, label, actor, items))
    }

    pub fn list_external_links_for_week(
        &self,
        week_start: &str,
    ) -> Result<Vec<ExternalLink>, RuntimeError> {
        self.with_store(|s| s.list_external_links_for_week(week_start))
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
        external_context: Vec<ExternalContextSnippet>,
    ) -> Result<PlanProposalView, RuntimeError> {
        ai_planner::run_ai_plan_with_context(
            self,
            ticket_seq,
            week_start,
            provider,
            model,
            preset,
            user_prompt,
            &external_context,
        )
    }
}
