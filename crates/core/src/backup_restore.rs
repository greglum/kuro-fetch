use chrono::{DateTime, Local, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

use crate::model::{BackupEntry, BackupInfo, CoreError, DayKey};
use crate::schema::{CURRENT_SCHEMA_VERSION, apply_pragmas, migrate};
use crate::settings::DEFAULT_CAPTURE_SHORTCUT;
use crate::{ExternalLink, SavedWorkbackPlan};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotPayload {
    pub schema_version: i64,
    pub settings: SnapshotSettings,
    #[serde(default)]
    pub goals: Vec<SnapshotGoal>,
    #[serde(default)]
    pub routines: Vec<SnapshotRoutine>,
    #[serde(default)]
    pub weeks: Vec<SnapshotWeek>,
    #[serde(default)]
    pub blocks: Vec<SnapshotBlock>,
    #[serde(default)]
    pub workback_plans: Vec<SavedWorkbackPlan>,
    #[serde(default)]
    pub external_links: Vec<ExternalLink>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotSettings {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_density")]
    pub density: String,
    #[serde(default = "default_surface")]
    pub surface: String,
    #[serde(default = "default_day_hours")]
    pub day_hours: i64,
    #[serde(default = "default_shortcut")]
    pub capture_shortcut: String,
    #[serde(default)]
    pub obsidian_dir: Option<String>,
    #[serde(default)]
    pub obsidian_export_subdir: Option<String>,
    #[serde(default)]
    pub ai_provider: Option<String>,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub ai_ollama_url: Option<String>,
    #[serde(default)]
    pub calendar_auto_sync: bool,
    #[serde(default)]
    pub hide_meeting_times: bool,
    #[serde(default)]
    pub sound_effects: bool,
}

fn default_theme() -> String {
    "system".to_string()
}
fn default_density() -> String {
    "comfortable".to_string()
}
fn default_surface() -> String {
    "slate".to_string()
}
fn default_day_hours() -> i64 {
    8
}
fn default_shortcut() -> String {
    DEFAULT_CAPTURE_SHORTCUT.to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotGoal {
    pub id: String,
    pub name: String,
    pub hue: i64,
    #[serde(default)]
    pub archived: bool,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotRoutine {
    pub id: String,
    pub text_md: String,
    pub days: Vec<DayKey>,
    #[serde(default)]
    pub minutes: Option<i64>,
    #[serde(default)]
    pub goal_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotWeek {
    pub id: String,
    pub start_date: String,
    #[serde(default)]
    pub intention: String,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default)]
    pub reflection_md: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotBlock {
    pub id: String,
    pub week_id: String,
    pub day_key: String,
    pub kind: String,
    pub text_md: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub minutes: Option<i64>,
    #[serde(default)]
    pub carries: i64,
    #[serde(default)]
    pub goal_id: Option<String>,
    pub sort_key: String,
    pub updated_at: String,
    #[serde(default)]
    pub event_day: Option<String>,
    #[serde(default)]
    pub prep_for: Option<String>,
    #[serde(default)]
    pub user_edited_text: bool,
    #[serde(default)]
    pub user_edited_minutes: bool,
    #[serde(default)]
    pub user_moved_day: bool,
}

const MAX_LISTED_BACKUPS: usize = 20;

/// List regular `.db` backup files inside `backup_dir`, newest first.
pub fn list_backups(backup_dir: &Path) -> Result<Vec<BackupEntry>, CoreError> {
    if !backup_dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(backup_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !name.starts_with("kuro-fetch-") || !name.ends_with(".db") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let modified_at = meta
            .modified()
            .ok()
            .map(|t| DateTime::<Utc>::from(t).to_rfc3339())
            .unwrap_or_default();
        entries.push(BackupEntry {
            path: path.to_string_lossy().to_string(),
            filename: name,
            bytes: meta.len() as i64,
            modified_at,
        });
    }
    entries.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| b.filename.cmp(&a.filename))
    });
    entries.truncate(MAX_LISTED_BACKUPS);
    Ok(entries)
}

/// Verify that `source_path` is a regular, unlinked, intact Kuro Fetch SQLite database.
pub fn validate_sqlite_backup(source_path: &Path) -> Result<(), CoreError> {
    let meta = std::fs::symlink_metadata(source_path).map_err(|e| {
        CoreError::Validation(format!(
            "backup file '{}' could not be read: {e}",
            source_path.display()
        ))
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::Validation(
            "backup source must be a regular file, not a symlink or directory".to_string(),
        ));
    }
    let conn = Connection::open_with_flags(source_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| CoreError::Validation(format!("invalid SQLite backup: {e}")))?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .map_err(|e| CoreError::Validation(format!("backup integrity check failed: {e}")))?;
    if integrity != "ok" {
        return Err(CoreError::Validation(format!(
            "backup failed SQLite integrity check: {integrity}"
        )));
    }
    let table_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master
         WHERE type = 'table' AND name IN ('schema_migrations','weeks','blocks','goals','settings')",
        [],
        |r| r.get(0),
    )?;
    if table_count != 5 {
        return Err(CoreError::Validation(
            "backup is not a valid Kuro Fetch database (missing required tables)".to_string(),
        ));
    }
    let max_version: Option<i64> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    let Some(ver) = max_version else {
        return Err(CoreError::Validation(
            "backup database has no applied schema migrations".to_string(),
        ));
    };
    if !(1..=CURRENT_SCHEMA_VERSION).contains(&ver) {
        return Err(CoreError::Validation(format!(
            "backup schema version {ver} is newer than supported v{CURRENT_SCHEMA_VERSION}"
        )));
    }
    Ok(())
}

pub(crate) fn create_safety_backup(
    live_conn: &Connection,
    backup_dir: &Path,
) -> Result<BackupInfo, CoreError> {
    std::fs::create_dir_all(backup_dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut final_path = backup_dir.join(format!("kuro-fetch-pre-restore-{stamp}.db"));
    let mut suffix = 1_usize;
    while final_path.exists() {
        final_path = backup_dir.join(format!("kuro-fetch-pre-restore-{stamp}-{suffix}.db"));
        suffix += 1;
    }
    let final_name = final_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("pre-restore.db");
    let tmp_path = backup_dir.join(format!(".{final_name}.tmp"));
    let _ = std::fs::remove_file(&tmp_path);
    {
        let mut dst = Connection::open(&tmp_path)?;
        let backup = rusqlite::backup::Backup::new(live_conn, &mut dst)?;
        backup.run_to_completion(128, Duration::from_millis(2), None)?;
    }
    std::fs::rename(&tmp_path, &final_path)?;
    let bytes = std::fs::metadata(&final_path)?.len() as i64;
    Ok(BackupInfo {
        path: final_path.to_string_lossy().to_string(),
        bytes,
        pruned_count: 0,
    })
}

/// Atomically copy `source_path` over `live_conn` using SQLite's online backup API after writing
/// a pre-restore safety backup, then ensure migrations up to current schema version.
pub fn restore_from_sqlite(
    live_conn: &mut Connection,
    source_path: &Path,
    backup_dir: &Path,
) -> Result<BackupInfo, CoreError> {
    validate_sqlite_backup(source_path)?;
    if let Some(live_raw) = live_conn.path().filter(|p| !p.is_empty())
        && let (Ok(src_real), Ok(live_real)) = (
            std::fs::canonicalize(source_path),
            std::fs::canonicalize(live_raw),
        )
        && src_real == live_real
    {
        return Err(CoreError::Validation(
            "cannot restore the active database onto itself".to_string(),
        ));
    }

    std::fs::create_dir_all(backup_dir)?;
    let stage_path = next_stage_restore_path(backup_dir);
    let _stage_guard = RestoreStageGuard::new(&stage_path);
    let stage_conn = {
        let src = Connection::open_with_flags(source_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut dst = Connection::open(&stage_path)?;
        {
            let backup = rusqlite::backup::Backup::new(&src, &mut dst)?;
            backup.run_to_completion(128, Duration::from_millis(2), None)?;
        }
        apply_pragmas(&dst)?;
        migrate(&mut dst)?;
        dst
    };

    let safety = create_safety_backup(live_conn, backup_dir)?;
    {
        let backup = rusqlite::backup::Backup::new(&stage_conn, live_conn)?;
        backup.run_to_completion(128, Duration::from_millis(2), None)?;
    }
    drop(stage_conn);
    apply_pragmas(live_conn)?;
    migrate(live_conn)?;
    Ok(safety)
}

struct RestoreStageGuard(std::path::PathBuf);

impl RestoreStageGuard {
    fn new(path: &Path) -> Self {
        cleanup_stage_files(path);
        Self(path.to_path_buf())
    }
}

impl Drop for RestoreStageGuard {
    fn drop(&mut self) {
        cleanup_stage_files(&self.0);
    }
}

fn cleanup_stage_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(s) = path.to_str() {
        let _ = std::fs::remove_file(format!("{s}-wal"));
        let _ = std::fs::remove_file(format!("{s}-shm"));
    }
}

fn next_stage_restore_path(backup_dir: &Path) -> std::path::PathBuf {
    let pid = std::process::id();
    let mut candidate = backup_dir.join(format!(".kuro-fetch-stage-restore-{pid}.db"));
    let mut suffix = 1_usize;
    while candidate.exists() {
        candidate = backup_dir.join(format!(".kuro-fetch-stage-restore-{pid}-{suffix}.db"));
        suffix += 1;
    }
    candidate
}

pub use crate::snapshot_restore::restore_from_json_snapshot;

impl crate::Store {
    pub fn restore_sqlite_backup(
        &mut self,
        source_path: &Path,
        backup_dir: &Path,
    ) -> Result<BackupInfo, CoreError> {
        restore_from_sqlite(&mut self.conn, source_path, backup_dir)
    }

    pub fn restore_json_snapshot(
        &mut self,
        json_text: &str,
        backup_dir: Option<&Path>,
    ) -> Result<BackupInfo, CoreError> {
        restore_from_json_snapshot(&mut self.conn, json_text, backup_dir)
    }
}
