//! Commands that touch files or apps outside the database: JSON snapshot export and URL opening.

use kuro_fetch_core::BackupInfo;
use std::path::PathBuf;
use tauri::State;

use crate::AppState;
use crate::commands::run_store;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("worker join error: {e}"))?
}

#[tauri::command]
pub async fn export_json_snapshot_to(
    state: State<'_, AppState>,
    target_path: String,
) -> Result<BackupInfo, String> {
    let json = run_store(&state, |s| s.export_json_snapshot()).await?;
    blocking(move || {
        let target = PathBuf::from(&target_path);
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or("invalid snapshot target path")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let file_name = target.file_name().ok_or("missing snapshot file name")?;
        let file = std::fs::canonicalize(parent)
            .map_err(|e| e.to_string())?
            .join(file_name);
        // Exclusive unique temp file inside the verified directory + rename prevents symlink escapes.
        write_atomic_exclusive(
            file.parent().ok_or("missing snapshot directory")?,
            &file,
            &file_name.to_string_lossy(),
            json.as_bytes(),
        )?;
        Ok(BackupInfo {
            path: file.to_string_lossy().to_string(),
            bytes: json.len() as i64,
            pruned_count: 0,
        })
    })
    .await
}

fn write_atomic_exclusive(
    dir: &std::path::Path,
    dest: &std::path::Path,
    stem: &str,
    bytes: &[u8],
) -> Result<(), String> {
    use std::io::Write;
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for attempt in 0..32_u32 {
        let tmp = dir.join(format!(".{stem}.{pid}.{nanos}.{attempt}.tmp"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut file) => {
                if let Err(err) = file
                    .write_all(bytes)
                    .and_then(|()| file.sync_all())
                    .and_then(|()| {
                        drop(file);
                        std::fs::rename(&tmp, dest)
                    })
                {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(err.to_string());
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    Err("failed to create unique snapshot temp file".to_string())
}

/// Item text can hold links from calendar titles or agents, so only read-only schemes open.
fn allowed_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["https://", "http://", "mailto:", "obsidian://open?"]
        .iter()
        .any(|p| lower.starts_with(p))
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    let url = url.trim().to_string();
    if url.is_empty() || url.chars().any(char::is_control) {
        return Err("invalid URL".to_string());
    }
    if !allowed_url(&url) {
        return Err("unsupported URL scheme".to_string());
    }
    blocking(move || {
        let status = std::process::Command::new("/usr/bin/open")
            .args(["--", &url])
            .status()
            .map_err(|e| format!("failed to launch open: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("open exited with status {status}"))
        }
    })
    .await
}
