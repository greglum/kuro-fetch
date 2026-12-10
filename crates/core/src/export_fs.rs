#[cfg(unix)]
#[path = "export_fs_unix.rs"]
mod unix_impl;

#[cfg(all(test, unix))]
mod tests {
    use super::unix_impl::write_confined_markdown_file;
    use crate::model::CoreError;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn export_aborts_when_destination_changes_mid_export() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("week.md");
        std::fs::write(&dest, "old").unwrap();
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = write_confined_markdown_file(None, &dest, |_| {
            std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o666)).unwrap();
            Ok(("new".into(), false))
        });
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");

        // In-place overwrite keeping inode and byte length must also abort before rename.
        let err = write_confined_markdown_file(None, &dest, |_| {
            let mut f = std::fs::OpenOptions::new().write(true).open(&dest)?;
            f.write_all(b"NEW")?;
            f.sync_all()?;
            Ok(("merged".into(), false))
        });
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "NEW");

        let fresh = dir.path().join("fresh.md");
        let err = write_confined_markdown_file(None, &fresh, |prev| {
            assert!(prev.is_none(), "destination starts absent");
            std::fs::write(&fresh, "racer").unwrap();
            Ok(("new".into(), false))
        });
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "racer");
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(names.len(), 2, "temp files must be cleaned up");
    }

    #[test]
    fn export_rolls_back_and_preserves_edit_written_after_precheck() {
        use std::ffi::OsStr;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("week.md");
        std::fs::write(&dest, "old").unwrap();
        let fd = super::unix_impl::open_root_dir(dir.path()).unwrap();
        let expected = super::unix_impl::open_read_no_follow_with_stat(&fd, OsStr::new("week.md"))
            .unwrap()
            .unwrap()
            .1;
        let tmp = dir.path().join(".week.tmp");
        std::fs::write(&tmp, "merged").unwrap();
        let c_tmp = super::unix_impl::cstr_from_os(OsStr::new(".week.tmp")).unwrap();
        let c_dest = super::unix_impl::cstr_from_os(OsStr::new("week.md")).unwrap();

        let err = super::unix_impl::replace_existing_with_hook(
            &fd,
            &c_tmp,
            &c_dest,
            expected,
            || {
                std::fs::write(&dest, "concurrent-editor-note").unwrap();
            },
            || {},
        );
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "concurrent-editor-note"
        );
        assert!(!tmp.exists(), "unmerged draft temp file must be removed");

        // Double race: a second save before rollback must not be deleted by cleanup.
        let expected2 = super::unix_impl::open_read_no_follow_with_stat(&fd, OsStr::new("week.md"))
            .unwrap()
            .unwrap()
            .1;
        std::fs::write(&tmp, "merged-2").unwrap();
        let err = super::unix_impl::replace_existing_with_hook(
            &fd,
            &c_tmp,
            &c_dest,
            expected2,
            || {
                std::fs::write(&dest, "first-concurrent-note").unwrap();
            },
            || {
                std::fs::write(&dest, "second-concurrent-note").unwrap();
            },
        );
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "first-concurrent-note"
        );
        assert_eq!(
            std::fs::read_to_string(&tmp).unwrap(),
            "second-concurrent-note"
        );
    }
}

#[cfg(not(unix))]
mod fallback_impl {
    use std::path::{Path, PathBuf};

    use crate::model::CoreError;

    pub(crate) fn write_confined_markdown_file(
        vault_root: Option<&Path>,
        file_path: &Path,
        merge: impl FnOnce(Option<&str>) -> Result<(String, bool), CoreError>,
    ) -> Result<(PathBuf, bool), CoreError> {
        let parent = file_path
            .parent()
            .ok_or_else(|| CoreError::Validation("invalid export target path".to_string()))?;
        let file_name = file_path
            .file_name()
            .ok_or_else(|| CoreError::Validation("missing export filename".to_string()))?;
        if let Some(root) = vault_root {
            let root_real = std::fs::canonicalize(root)?;
            std::fs::create_dir_all(parent)?;
            let canon_parent = std::fs::canonicalize(parent)?;
            if !canon_parent.starts_with(&root_real) {
                return Err(CoreError::Validation(
                    "export destination must stay inside the configured Obsidian folder"
                        .to_string(),
                ));
            }
        } else {
            std::fs::create_dir_all(parent)?;
        }
        let canon_parent = std::fs::canonicalize(parent)?;
        let dest = canon_parent.join(file_name);
        let existing = match std::fs::symlink_metadata(&dest) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(CoreError::Validation(
                    "export destination must not be a symlink".to_string(),
                ));
            }
            Ok(m) if m.file_type().is_file() => Some(std::fs::read_to_string(&dest)?),
            Ok(_) => {
                return Err(CoreError::Validation(
                    "export destination must be a regular file".to_string(),
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let (final_content, preserved_notes) = merge(existing.as_deref())?;
        let tmp = canon_parent.join(format!(
            ".kuro.{}.{}.tmp",
            std::process::id(),
            crate::week_math::next_hlc()
        ));
        std::fs::write(&tmp, final_content.as_bytes())?;
        std::fs::rename(&tmp, &dest)?;
        Ok((dest, preserved_notes))
    }
}

#[cfg(unix)]
pub(crate) use unix_impl::write_confined_markdown_file;

#[cfg(not(unix))]
pub(crate) use fallback_impl::write_confined_markdown_file;
