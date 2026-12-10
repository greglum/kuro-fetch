pub mod ai_planner;
pub(crate) mod ai_planner_cli;
pub mod ai_process;
#[cfg(target_os = "macos")]
pub(crate) mod ai_process_probe;
pub mod ai_prompt;
pub mod ai_providers;
pub mod ai_validate;
pub mod external;
pub mod mcp_connect;
pub mod mcp_probe;
pub mod ollama_http;

use ai_process::AiProcessState;
use kuro_fetch_core::{BackupInfo, CoreError, Store, resolve_default_db_path};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub use ai_providers::AiProviderStatus;
pub use ai_validate::{PlanProposalView, ProposalMutationView};
pub use mcp_connect::{McpClientCommand, McpConnectInfo, PromptRecipe};
pub use mcp_probe::McpProbeResult;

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

pub struct KuroRuntime {
    pub(crate) store: Arc<Mutex<Store>>,
    pub(crate) db_path: Arc<PathBuf>,
    pub(crate) backup_dir: Arc<PathBuf>,
    pub(crate) ai_process_state: Arc<Mutex<AiProcessState>>,
    pub(crate) ai_run_seq: Arc<AtomicU64>,
    pub(crate) ai_shutting_down: Arc<AtomicBool>,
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
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            db_path: Arc::new(db_path.to_path_buf()),
            backup_dir: Arc::new(backup_dir),
            ai_process_state: Arc::new(Mutex::new(AiProcessState::default())),
            ai_run_seq: Arc::new(AtomicU64::new(0)),
            ai_shutting_down: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn open_in_memory() -> Result<Self, RuntimeError> {
        let store = Store::open_in_memory()?;
        let backup_dir = std::env::temp_dir().join("kuro-fetch-in-memory-backups");
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            db_path: Arc::new(PathBuf::from(":memory:")),
            backup_dir: Arc::new(backup_dir),
            ai_process_state: Arc::new(Mutex::new(AiProcessState::default())),
            ai_run_seq: Arc::new(AtomicU64::new(0)),
            ai_shutting_down: Arc::new(AtomicBool::new(false)),
        })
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
        self.ai_run_seq.fetch_add(1, Ordering::SeqCst);
        ai_process::terminate_active_pid(&self.ai_process_state);
    }

    pub fn shutdown_ai(&self) {
        self.ai_shutting_down.store(true, Ordering::SeqCst);
        self.ai_run_seq.fetch_add(1, Ordering::SeqCst);
        ai_process::shutdown_active_pid(&self.ai_process_state, &self.ai_shutting_down);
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
}
