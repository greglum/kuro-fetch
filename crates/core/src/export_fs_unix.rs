use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::model::CoreError;

pub(super) fn cstr_from_os(s: &OsStr) -> Result<CString, CoreError> {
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

pub(super) fn open_root_dir(root: &Path) -> Result<OwnedFd, CoreError> {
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
pub(super) struct DestIdentity {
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

fn dest_changed() -> CoreError {
    CoreError::Validation("export destination changed during export; try again".to_string())
}

fn preserved_conflict_err(c_tmp: &CString) -> CoreError {
    let recovery = c_tmp.to_string_lossy();
    CoreError::Validation(format!(
        "export destination changed during export; earlier concurrent save preserved at {recovery}"
    ))
}

fn is_unsupported(err: &std::io::Error, extra: &[i32]) -> bool {
    err.raw_os_error().is_some_and(|code| {
        matches!(code, libc::ENOTSUP | libc::EOPNOTSUPP | libc::ENOSYS) || extra.contains(&code)
    })
}

struct TempFileGuard<'a> {
    parent_fd: &'a OwnedFd,
    name: &'a CString,
    armed: bool,
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            // SAFETY: `parent_fd` is open and `name` is a single validated component inside it.
            unsafe { libc::unlinkat(self.parent_fd.as_raw_fd(), self.name.as_ptr(), 0) };
        }
    }
}

fn identity_from_stat(st: &libc::stat) -> Result<DestIdentity, CoreError> {
    let kind = st.st_mode & libc::S_IFMT;
    if kind == libc::S_IFLNK {
        return Err(symlink_rejected());
    }
    if kind != libc::S_IFREG {
        return Err(CoreError::Validation(
            "export destination must be a regular file".to_string(),
        ));
    }
    // `libc::stat` integer field widths vary across Unix targets, so widening casts are intentional.
    #[allow(clippy::unnecessary_cast)]
    Ok(DestIdentity {
        dev: st.st_dev as u64,
        ino: st.st_ino as u64,
        mode: u32::from(st.st_mode) & 0o777,
        size: st.st_size as u64,
        mtime: st.st_mtime as i64,
        mtime_nsec: st.st_mtime_nsec as i64,
        ctime: st.st_ctime as i64,
        ctime_nsec: st.st_ctime_nsec as i64,
    })
}

/// Open the destination once with `O_NOFOLLOW` and read its content and identity from that
/// same descriptor, so the two can never describe different files.
pub(super) fn open_read_no_follow_with_stat(
    parent_fd: &OwnedFd,
    file_name: &OsStr,
) -> Result<Option<(String, DestIdentity)>, CoreError> {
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
    // SAFETY: `st` is a zero-initialized plain C struct filled by `fstat`.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `file` owns an open non-symlink descriptor.
    if unsafe { libc::fstat(file.as_raw_fd(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let identity = identity_from_stat(&st)?;
    let mut out = String::new();
    file.read_to_string(&mut out)?;
    Ok(Some((out, identity)))
}

fn try_rename_atx(
    parent_fd: &OwnedFd,
    a: &CString,
    b: &CString,
    swap: bool,
) -> Result<bool, CoreError> {
    #[cfg(target_vendor = "apple")]
    // SAFETY: both names are validated single components inside `parent_fd`.
    let rc = unsafe {
        let flags = if swap {
            libc::RENAME_SWAP
        } else {
            libc::RENAME_EXCL
        };
        libc::renameatx_np(
            parent_fd.as_raw_fd(),
            a.as_ptr(),
            parent_fd.as_raw_fd(),
            b.as_ptr(),
            flags,
        )
    };
    #[cfg(target_os = "linux")]
    // SAFETY: `SYS_renameat2` takes valid dir fds, NUL-terminated names, and NOREPLACE/EXCHANGE.
    let rc = unsafe {
        let flags: u32 = if swap { 2 } else { 1 };
        libc::syscall(
            libc::SYS_renameat2,
            parent_fd.as_raw_fd(),
            a.as_ptr(),
            parent_fd.as_raw_fd(),
            b.as_ptr(),
            flags,
        ) as libc::c_int
    };
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        let _ = (parent_fd, a, b, swap);
        return Ok(false);
    }
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        if rc == 0 {
            return Ok(true);
        }
        let err = std::io::Error::last_os_error();
        let race = if swap { libc::ENOENT } else { libc::EEXIST };
        if err.raw_os_error() == Some(race) {
            return Err(dest_changed());
        }
        if is_unsupported(&err, &[libc::EINVAL]) {
            return Ok(false);
        }
        Err(err.into())
    }
}

fn publish_absent_dest(
    parent_fd: &OwnedFd,
    c_tmp: &CString,
    c_dest: &CString,
) -> Result<(), CoreError> {
    let mut tmp_guard = TempFileGuard {
        parent_fd,
        name: c_tmp,
        armed: true,
    };
    if try_rename_atx(parent_fd, c_tmp, c_dest, false)? {
        tmp_guard.armed = false;
        return Ok(());
    }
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
    if rc == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EEXIST) {
        return Err(dest_changed());
    }
    if is_unsupported(&err, &[libc::EPERM, libc::EXDEV, libc::EMLINK]) {
        return Err(CoreError::Io(
            "filesystem does not support atomic no-replace file creation for export".to_string(),
        ));
    }
    Err(err.into())
}

fn stat_identity_no_follow(
    parent_fd: &OwnedFd,
    c_name: &CString,
) -> Result<Option<DestIdentity>, CoreError> {
    // SAFETY: `st` is a zero-initialized plain C struct filled by `fstatat`.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `parent_fd` is valid and `c_name` is a single NUL-terminated component.
    let rc = unsafe {
        libc::fstatat(
            parent_fd.as_raw_fd(),
            c_name.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        return if err.raw_os_error() == Some(libc::ENOENT) {
            Ok(None)
        } else {
            Err(err.into())
        };
    }
    identity_from_stat(&st).map(Some)
}

/// Fail unless `c_name` still has exact `expected` identity (including `ctime`).
fn verify_unchanged(
    parent_fd: &OwnedFd,
    c_name: &CString,
    expected: DestIdentity,
) -> Result<(), CoreError> {
    if stat_identity_no_follow(parent_fd, c_name)? != Some(expected) {
        return Err(dest_changed());
    }
    Ok(())
}

/// Compare displaced identity after `RENAME_SWAP` (which updates `ctime` on rename/swap).
fn matches_swapped_identity(current: Option<DestIdentity>, e: DestIdentity) -> bool {
    current.is_some_and(|c| {
        (c.dev, c.ino, c.mode, c.size, c.mtime, c.mtime_nsec)
            == (e.dev, e.ino, e.mode, e.size, e.mtime, e.mtime_nsec)
    })
}

pub(super) fn replace_existing_with_hook(
    parent_fd: &OwnedFd,
    c_tmp: &CString,
    c_dest: &CString,
    expected: DestIdentity,
    after_precheck: impl FnOnce(),
    after_first_swap: impl FnOnce(),
) -> Result<(), CoreError> {
    let mut tmp_guard = TempFileGuard {
        parent_fd,
        name: c_tmp,
        armed: true,
    };
    let Some(tmp_id) = stat_identity_no_follow(parent_fd, c_tmp)? else {
        return Err(dest_changed());
    };
    verify_unchanged(parent_fd, c_dest, expected)?;
    after_precheck();
    if !try_rename_atx(parent_fd, c_tmp, c_dest, true)? {
        return Err(CoreError::Io(
            "filesystem does not support atomic swap for safe export replacement".to_string(),
        ));
    }
    let displaced = stat_identity_no_follow(parent_fd, c_tmp);
    if matches!(displaced, Ok(cur) if matches_swapped_identity(cur, expected)) {
        return Ok(());
    }
    after_first_swap();
    // Only swap `c_tmp` back onto `c_dest` when `c_dest` still holds our draft; never overwrite
    // a newer concurrent editor save, and surface the recovery path whenever `c_tmp` is kept.
    match stat_identity_no_follow(parent_fd, c_dest) {
        Ok(Some(dest_now)) if matches_swapped_identity(Some(dest_now), tmp_id) => {
            if matches!(try_rename_atx(parent_fd, c_tmp, c_dest, true), Ok(true))
                && let Ok(returned) = stat_identity_no_follow(parent_fd, c_tmp)
                && matches_swapped_identity(returned, tmp_id)
            {
                return Err(dest_changed());
            }
            tmp_guard.armed = false;
            Err(preserved_conflict_err(c_tmp))
        }
        Ok(None) => {
            tmp_guard.armed = false;
            if matches!(try_rename_atx(parent_fd, c_tmp, c_dest, false), Ok(true)) {
                return Err(dest_changed());
            }
            Err(preserved_conflict_err(c_tmp))
        }
        _ => {
            tmp_guard.armed = false;
            Err(preserved_conflict_err(c_tmp))
        }
    }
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
        let mut write_guard = TempFileGuard {
            parent_fd,
            name: &c_tmp,
            armed: true,
        };
        // SAFETY: `fd >= 0` is exclusively owned by this `File`.
        let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let written = existing_mode
            .map_or(Ok(()), |mode| {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(mode))
            })
            .and_then(|()| file.write_all(bytes))
            .and_then(|()| file.sync_all());
        drop(file);
        written?;
        write_guard.armed = false;

        let Some(expected_id) = expected else {
            return publish_absent_dest(parent_fd, &c_tmp, &c_dest);
        };
        return replace_existing_with_hook(parent_fd, &c_tmp, &c_dest, expected_id, || {}, || {});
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
