#[cfg(unix)]
mod unix_impl {
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Component, Path, PathBuf};

    use crate::model::CoreError;

    fn cstr_from_os(s: &OsStr) -> Result<CString, CoreError> {
        CString::new(s.as_bytes())
            .map_err(|_| CoreError::Validation("path contains interior NUL byte".to_string()))
    }

    fn map_traverse_err(err: std::io::Error) -> CoreError {
        if matches!(err.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOTDIR)) {
            CoreError::Validation("export destination must not traverse a symlink".to_string())
        } else {
            err.into()
        }
    }

    fn open_root_dir(root: &Path) -> Result<OwnedFd, CoreError> {
        let c_root = cstr_from_os(root.as_os_str())?;
        // SAFETY: `c_root` is NUL-terminated and points to the directory path to open.
        let fd = unsafe {
            libc::open(
                c_root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: `fd >= 0` is a freshly opened descriptor owned exclusively here.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    fn open_subdir_nofollow(dir: &OwnedFd, name: &OsStr) -> Result<OwnedFd, CoreError> {
        let c_name = cstr_from_os(name)?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        // SAFETY: `dir` is an open directory fd and `c_name` is a single NUL-terminated component.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), c_name.as_ptr(), flags) };
        if fd >= 0 {
            // SAFETY: `fd >= 0` is a newly opened directory descriptor.
            return Ok(unsafe { OwnedFd::from_raw_fd(fd) });
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::ENOENT) {
            return Err(map_traverse_err(err));
        }
        // SAFETY: `dir` is open and `c_name` is a single segment without `/`.
        let mk = unsafe { libc::mkdirat(dir.as_raw_fd(), c_name.as_ptr(), 0o755) };
        if mk < 0 {
            let mk_err = std::io::Error::last_os_error();
            if mk_err.raw_os_error() != Some(libc::EEXIST) {
                return Err(mk_err.into());
            }
        }
        // SAFETY: retrying with O_DIRECTORY | O_NOFOLLOW guarantees no symlink race succeeded.
        let fd2 = unsafe { libc::openat(dir.as_raw_fd(), c_name.as_ptr(), flags) };
        if fd2 < 0 {
            return Err(map_traverse_err(std::io::Error::last_os_error()));
        }
        // SAFETY: `fd2 >= 0` is newly opened.
        Ok(unsafe { OwnedFd::from_raw_fd(fd2) })
    }

    /// Identity of an existing destination: device, inode, permission bits, size, and timestamps.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct DestIdentity {
        dev: u64,
        ino: u64,
        mode: u32,
        size: u64,
        mtime: i64,
        mtime_nsec: i64,
        ctime: i64,
        ctime_nsec: i64,
    }

    fn symlink_rejected() -> CoreError {
        CoreError::Validation("export destination must not be a symlink".to_string())
    }

    fn not_regular() -> CoreError {
        CoreError::Validation("export destination must be a regular file".to_string())
    }

    /// Open the destination once with `O_NOFOLLOW` and read its content and identity from that
    /// same descriptor, so the two can never describe different files.
    fn open_read_no_follow_with_stat(
        parent_fd: &OwnedFd,
        file_name: &OsStr,
    ) -> Result<Option<(String, DestIdentity)>, CoreError> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let c_name = cstr_from_os(file_name)?;
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
        // SAFETY: `parent_fd` is an open directory fd and `c_name` is a single filename.
        let fd = unsafe { libc::openat(parent_fd.as_raw_fd(), c_name.as_ptr(), flags) };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            return match err.raw_os_error() {
                Some(libc::ENOENT) => Ok(None),
                Some(libc::ELOOP) => Err(symlink_rejected()),
                _ => Err(err.into()),
            };
        }
        // SAFETY: `fd >= 0` is exclusively owned by this `File`.
        let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let meta = file.metadata()?;
        if !meta.file_type().is_file() {
            return Err(not_regular());
        }
        let identity = DestIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
            mode: meta.permissions().mode() & 0o777,
            size: meta.size(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
        };
        let mut out = String::new();
        file.read_to_string(&mut out)?;
        Ok(Some((out, identity)))
    }

    /// Fail unless the destination is still exactly what was read (or still absent).
    fn verify_unchanged(
        parent_fd: &OwnedFd,
        c_dest: &CString,
        expected: Option<DestIdentity>,
    ) -> Result<(), CoreError> {
        // SAFETY: `st` is a zero-initialized plain C struct filled by `fstatat`.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `parent_fd` is valid and `c_dest` is a single NUL-terminated component.
        let rc = unsafe {
            libc::fstatat(
                parent_fd.as_raw_fd(),
                c_dest.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        let kind = st.st_mode & libc::S_IFMT;
        let current = match rc {
            0 if kind == libc::S_IFLNK => return Err(symlink_rejected()),
            0 if kind == libc::S_IFREG => Some(DestIdentity {
                dev: st.st_dev as u64,
                ino: st.st_ino as u64,
                mode: u32::from(st.st_mode) & 0o777,
                size: st.st_size as u64,
                mtime: st.st_mtime as i64,
                mtime_nsec: st.st_mtime_nsec as i64,
                ctime: st.st_ctime as i64,
                ctime_nsec: st.st_ctime_nsec as i64,
            }),
            0 => return Err(not_regular()),
            _ => {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::ENOENT) {
                    return Err(err.into());
                }
                None
            }
        };
        if current != expected {
            return Err(CoreError::Validation(
                "export destination changed during export; try again".to_string(),
            ));
        }
        Ok(())
    }

    fn write_atomic_in_dir(
        parent_fd: &OwnedFd,
        file_name: &OsStr,
        bytes: &[u8],
        expected: Option<DestIdentity>,
    ) -> Result<(), CoreError> {
        let c_dest = cstr_from_os(file_name)?;
        let stem = file_name.to_str().unwrap_or("kuro-fetch-export");
        let pid = std::process::id();
        // A replacement keeps the destination's permission bits, so a private 0600 note never
        // widens to 0644. The temp file starts owner-only and is widened only to that mode.
        let existing_mode = expected.map(|id| id.mode);
        let create_mode = existing_mode.map_or(0o644, |_| 0o600);
        for attempt in 0..32_u32 {
            let nonce = crate::week_math::next_hlc();
            let tmp_name = format!(".{stem}.{pid}.{nonce}.{attempt}.tmp");
            let c_tmp = CString::new(tmp_name)
                .map_err(|_| CoreError::Validation("invalid temp filename".to_string()))?;
            let flags =
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
            // SAFETY: creates a unique temporary regular file inside `parent_fd` only.
            let fd = unsafe {
                libc::openat(
                    parent_fd.as_raw_fd(),
                    c_tmp.as_ptr(),
                    flags,
                    create_mode as libc::c_int,
                )
            };
            if fd < 0 {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EEXIST) {
                    continue;
                }
                return Err(err.into());
            }
            // SAFETY: `fd >= 0` is exclusively owned by this `File`.
            let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
            let written = existing_mode
                .map_or(Ok(()), |mode| {
                    use std::os::unix::fs::PermissionsExt;
                    file.set_permissions(std::fs::Permissions::from_mode(mode))
                })
                .and_then(|()| file.write_all(bytes))
                .and_then(|()| file.sync_all());
            if let Err(err) = written {
                drop(file);
                // SAFETY: clean up our own temp file inside `parent_fd`.
                unsafe { libc::unlinkat(parent_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
                return Err(err.into());
            }
            drop(file);

            if expected.is_none() {
                // SAFETY: both paths are validated single components inside `parent_fd`.
                let rc = unsafe {
                    libc::linkat(
                        parent_fd.as_raw_fd(),
                        c_tmp.as_ptr(),
                        parent_fd.as_raw_fd(),
                        c_dest.as_ptr(),
                        0,
                    )
                };
                let link_err = (rc < 0).then(std::io::Error::last_os_error);
                // SAFETY: always clean up the temp link name regardless of `linkat` outcome.
                unsafe { libc::unlinkat(parent_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
                if let Some(err) = link_err {
                    if err.raw_os_error() == Some(libc::EEXIST) {
                        return Err(CoreError::Validation(
                            "export destination changed during export; try again".to_string(),
                        ));
                    }
                    return Err(err.into());
                }
                return Ok(());
            }

            if let Err(err) = verify_unchanged(parent_fd, &c_dest, expected) {
                // SAFETY: clean up our own temp file before rejecting a changed destination.
                unsafe { libc::unlinkat(parent_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
                return Err(err);
            }
            // SAFETY: both paths are validated single components inside `parent_fd`.
            if unsafe {
                libc::renameat(
                    parent_fd.as_raw_fd(),
                    c_tmp.as_ptr(),
                    parent_fd.as_raw_fd(),
                    c_dest.as_ptr(),
                )
            } < 0
            {
                let err = std::io::Error::last_os_error();
                // SAFETY: clean up orphaned temp file on rename failure.
                unsafe { libc::unlinkat(parent_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
                return Err(err.into());
            }
            return Ok(());
        }
        Err(CoreError::Io(
            "failed to create unique export temp file".to_string(),
        ))
    }

    pub(crate) fn write_confined_markdown_file(
        vault_root: Option<&Path>,
        file_path: &Path,
        merge: impl FnOnce(Option<&str>) -> Result<(String, bool), CoreError>,
    ) -> Result<(PathBuf, bool), CoreError> {
        let (parent_fd, file_name, display_path) = if let Some(root) = vault_root {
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
            let mut dir_fd = open_root_dir(&root_real)?;
            let mut display_path = root_real;
            for part in parent_comps {
                dir_fd = open_subdir_nofollow(&dir_fd, part)?;
                display_path.push(part);
            }
            display_path.push(file_name);
            (dir_fd, file_name.to_os_string(), display_path)
        } else {
            let parent = file_path
                .parent()
                .ok_or_else(|| CoreError::Validation("invalid export target path".to_string()))?;
            let file_name = file_path
                .file_name()
                .ok_or_else(|| CoreError::Validation("missing export filename".to_string()))?;
            std::fs::create_dir_all(parent)?;
            let canonical_parent = std::fs::canonicalize(parent)?;
            let dir_fd = open_root_dir(&canonical_parent)?;
            let display_path = canonical_parent.join(file_name);
            (dir_fd, file_name.to_os_string(), display_path)
        };

        let existing = open_read_no_follow_with_stat(&parent_fd, &file_name)?;
        let (content, identity) = existing.map_or((None, None), |(c, id)| (Some(c), Some(id)));
        let (final_content, preserved_notes) = merge(content.as_deref())?;
        write_atomic_in_dir(&parent_fd, &file_name, final_content.as_bytes(), identity)?;
        Ok((display_path, preserved_notes))
    }
}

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
