use kuro_fetch_core::{BackupInfo, sanitize_external_url};
use std::path::Path;

use crate::RuntimeError;

pub fn write_json_snapshot_file(target: &Path, json: &str) -> Result<BackupInfo, RuntimeError> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| RuntimeError::Validation("invalid snapshot target path".to_string()))?;
    std::fs::create_dir_all(parent).map_err(|e| RuntimeError::Io(e.to_string()))?;
    let file_name = target
        .file_name()
        .ok_or_else(|| RuntimeError::Validation("missing snapshot file name".to_string()))?;
    let file = std::fs::canonicalize(parent)
        .map_err(|e| RuntimeError::Io(e.to_string()))?
        .join(file_name);
    write_atomic_exclusive(
        file.parent()
            .ok_or_else(|| RuntimeError::Validation("missing snapshot directory".to_string()))?,
        &file,
        &file_name.to_string_lossy(),
        json.as_bytes(),
    )?;
    Ok(BackupInfo {
        path: file.to_string_lossy().to_string(),
        bytes: json.len() as i64,
        pruned_count: 0,
    })
}

fn write_atomic_exclusive(
    dir: &Path,
    dest: &Path,
    stem: &str,
    bytes: &[u8],
) -> Result<(), RuntimeError> {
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
                    return Err(RuntimeError::Io(err.to_string()));
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(RuntimeError::Io(err.to_string())),
        }
    }
    Err(RuntimeError::Io(
        "failed to create unique snapshot temp file".to_string(),
    ))
}

/// Item text can hold links from calendar titles or agents, so only read-only schemes open.
pub fn allowed_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["https://", "http://", "mailto:", "obsidian://open?"]
        .iter()
        .any(|p| lower.starts_with(p))
}

pub fn validate_external_url(raw: &str) -> Result<String, RuntimeError> {
    sanitize_external_url(raw).map_err(|e| RuntimeError::Validation(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn validates_allowed_urls_and_rejects_control_chars_or_unsafe_schemes() {
        assert_eq!(
            validate_external_url("  HTTPS://example.com/a ").unwrap(),
            "HTTPS://example.com/a"
        );
        assert!(validate_external_url("obsidian://open?vault=main").is_ok());
        assert!(validate_external_url("mailto:hi@example.com").is_ok());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("obsidian://new?file=x").is_err());
        assert!(validate_external_url("https://example.com\n").is_err());
        assert!(validate_external_url("   ").is_err());
    }

    #[test]
    fn strips_signed_parameters_and_rejects_embedded_credentials() {
        assert_eq!(
            validate_external_url("https://example.com/a?id=7&token=s3cret&X-Amz-Signature=abc")
                .unwrap(),
            "https://example.com/a?id=7"
        );
        for bad in [
            "https://user:pass@example.com/a",
            "https://example.com/cb#access_token=abc",
        ] {
            assert!(
                matches!(validate_external_url(bad), Err(RuntimeError::Validation(_))),
                "{bad}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_replaces_destination_symlink_without_following_it() {
        let dir = tempdir().unwrap();
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, "untouched").unwrap();
        let dest = dir.path().join("snap.json");
        std::os::unix::fs::symlink(&outside, &dest).unwrap();

        let info = write_json_snapshot_file(&dest, "{\"ok\":true}").unwrap();
        assert_eq!(info.bytes, 11);
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "untouched");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "{\"ok\":true}");
        assert!(
            !std::fs::symlink_metadata(&dest)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
