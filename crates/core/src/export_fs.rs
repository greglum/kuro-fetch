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
        let err_msg = format!("{:?}", err);
        assert!(
            err_msg.contains(".week.tmp"),
            "double race error should name recovery file: {err_msg}"
        );
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "second-concurrent-note"
        );
        assert_eq!(
            std::fs::read_to_string(&tmp).unwrap(),
            "first-concurrent-note"
        );
    }

    #[test]
    fn unconfined_bare_relative_filename_exports_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let rel_path = std::path::Path::new("review.md");
        // Run inside isolated temp dir; restore CWD unconditionally.
        struct CwdGuard(std::path::PathBuf);
        impl Drop for CwdGuard {
            fn drop(&mut self) {
                let _ = std::env::set_current_dir(&self.0);
            }
        }
        static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _lock = CWD_LOCK.lock().unwrap();
        let prev = std::env::current_dir().unwrap();
        let _guard = CwdGuard(prev);
        std::env::set_current_dir(dir.path()).unwrap();

        let (written, preserved) =
            write_confined_markdown_file(None, rel_path, |_| Ok(("hello\n".into(), false)))
                .expect("bare relative filename must succeed");
        assert!(!preserved);
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "hello\n");
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::fallback_impl::write_confined_markdown_file;
    use crate::model::CoreError;

    #[test]
    fn fallback_rejects_traversal_before_creating_dirs() {
        let outer = tempfile::tempdir().unwrap();
        let vault = outer.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();

        let escape_dir = outer.path().join("escape");
        let escaped_note = vault.join("..").join("escape").join("note.md");
        let err = write_confined_markdown_file(Some(&vault), &escaped_note, |_| {
            Ok(("nope".into(), false))
        });
        assert!(matches!(err, Err(CoreError::Validation(_))), "{err:?}");
        assert!(
            !escape_dir.exists(),
            "fallback_impl must not create directories outside vault_root"
        );
    }

    #[test]
    fn fallback_cleans_temp_file_on_rename_error() {
        let outer = tempfile::tempdir().unwrap();
        let vault = outer.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();

        let dir_dest = vault.join("raced-dir.md");
        let err = write_confined_markdown_file(None, &dir_dest, |_| {
            std::fs::create_dir_all(&dir_dest).unwrap();
            Ok(("body".into(), false))
        });
        assert!(err.is_err());
        let entries: Vec<_> = std::fs::read_dir(&vault)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            entries,
            vec!["raced-dir.md"],
            "temp file leaked: {entries:?}"
        );
    }
}

#[cfg(any(not(unix), test))]
mod fallback_impl {
    use std::fs::OpenOptions;
    use std::io::{ErrorKind, Write};
    use std::path::{Component, Path, PathBuf};

    use crate::model::CoreError;

    struct FallbackTempGuard<'a>(&'a Path, bool);

    impl<'a> FallbackTempGuard<'a> {
        fn disarm(&mut self) {
            self.1 = false;
        }
    }

    impl Drop for FallbackTempGuard<'_> {
        fn drop(&mut self) {
            if self.1 {
                let _ = std::fs::remove_file(self.0);
            }
        }
    }

    pub(crate) fn write_confined_markdown_file(
        vault_root: Option<&Path>,
        file_path: &Path,
        merge: impl FnOnce(Option<&str>) -> Result<(String, bool), CoreError>,
    ) -> Result<(PathBuf, bool), CoreError> {
        let (canon_parent, file_name) = if let Some(root) = vault_root {
            let root_real = std::fs::canonicalize(root)?;
            let rel = file_path
                .strip_prefix(&root_real)
                .or_else(|_| file_path.strip_prefix(root))
                .map_err(|_| {
                    CoreError::Validation(
                        "export destination must stay inside the configured Obsidian folder"
                            .to_string(),
                    )
                })?;
            let mut comps = Vec::new();
            for comp in rel.components() {
                match comp {
                    Component::Normal(s) => comps.push(s),
                    Component::CurDir => {}
                    Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                        return Err(CoreError::Validation(
                            "export destination contains invalid path component".to_string(),
                        ));
                    }
                }
            }
            let Some((file_name, parent_comps)) = comps.split_last() else {
                return Err(CoreError::Validation("missing export filename".to_string()));
            };
            let mut dir = root_real.clone();
            for part in parent_comps {
                dir.push(part);
                match std::fs::symlink_metadata(&dir) {
                    Ok(m) if m.file_type().is_symlink() => {
                        return Err(CoreError::Validation(
                            "export destination must not traverse a symlink".to_string(),
                        ));
                    }
                    Ok(m) if m.file_type().is_dir() => {}
                    Ok(_) => {
                        return Err(CoreError::Io(
                            "export parent path is not a directory".to_string(),
                        ));
                    }
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        if let Err(mk_err) = std::fs::create_dir(&dir)
                            && mk_err.kind() != ErrorKind::AlreadyExists
                        {
                            return Err(mk_err.into());
                        }
                        let m = std::fs::symlink_metadata(&dir)?;
                        if m.file_type().is_symlink() || !m.file_type().is_dir() {
                            return Err(CoreError::Validation(
                                "export destination must not traverse a symlink".to_string(),
                            ));
                        }
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            let canon_parent = std::fs::canonicalize(&dir)?;
            if !canon_parent.starts_with(&root_real) {
                return Err(CoreError::Validation(
                    "export destination must stay inside the configured Obsidian folder"
                        .to_string(),
                ));
            }
            (canon_parent, (*file_name).to_os_string())
        } else {
            let parent = match file_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                Some(_) => Path::new("."),
                None => {
                    return Err(CoreError::Validation(
                        "invalid export target path".to_string(),
                    ));
                }
            };
            let file_name = file_path
                .file_name()
                .ok_or_else(|| CoreError::Validation("missing export filename".to_string()))?;
            std::fs::create_dir_all(parent)?;
            (std::fs::canonicalize(parent)?, file_name.to_os_string())
        };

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
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let (final_content, preserved_notes) = merge(existing.as_deref())?;

        for attempt in 0..32_u32 {
            let tmp = canon_parent.join(format!(
                ".kuro.{}.{}.{}.tmp",
                std::process::id(),
                crate::week_math::next_hlc(),
                attempt
            ));
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
                Ok(f) => f,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            };
            let mut guard = FallbackTempGuard(&tmp, true);
            file.write_all(final_content.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, &dest)?;
            guard.disarm();
            return Ok((dest, preserved_notes));
        }
        Err(CoreError::Io(
            "failed to create unique export temp file".to_string(),
        ))
    }
}

#[cfg(unix)]
pub(crate) use unix_impl::write_confined_markdown_file;

#[cfg(not(unix))]
pub(crate) use fallback_impl::write_confined_markdown_file;
