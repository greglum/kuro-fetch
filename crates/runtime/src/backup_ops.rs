use kuro_fetch_core::{BackupEntry, BackupInfo};
use std::path::Path;

use crate::{KuroRuntime, RuntimeError};

const MAX_JSON_SNAPSHOT_BYTES: u64 = 32 * 1024 * 1024;

impl KuroRuntime {
    pub fn list_backups(&self) -> Result<Vec<BackupEntry>, RuntimeError> {
        Ok(kuro_fetch_core::backup_restore::list_backups(
            &self.backup_dir,
        )?)
    }

    pub fn restore_sqlite_backup(&self, source_path: &Path) -> Result<BackupInfo, RuntimeError> {
        let dir = std::sync::Arc::clone(&self.backup_dir);
        self.with_store_mut(|s| s.restore_sqlite_backup(source_path, &dir))
    }

    pub fn restore_json_snapshot_from(
        &self,
        source_path: &Path,
    ) -> Result<BackupInfo, RuntimeError> {
        let meta = std::fs::symlink_metadata(source_path)
            .map_err(|e| RuntimeError::Validation(format!("snapshot file error: {e}")))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(RuntimeError::Validation(
                "JSON snapshot must be a regular file, not a symlink".to_string(),
            ));
        }
        if meta.len() > MAX_JSON_SNAPSHOT_BYTES {
            return Err(RuntimeError::Validation(
                "JSON snapshot exceeds 32 MiB size limit".to_string(),
            ));
        }
        let text = std::fs::read_to_string(source_path)
            .map_err(|e| RuntimeError::Io(format!("could not read JSON snapshot: {e}")))?;
        let dir = std::sync::Arc::clone(&self.backup_dir);
        self.with_store_mut(|s| s.restore_json_snapshot(&text, Some(&dir)))
    }
}
