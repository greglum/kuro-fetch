use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::settings::expand_tilde_path;
use crate::week_math::stable_id;
use crate::{CoreError, validate_connector_id};

const MAX_DEPTH: usize = 12;
const MAX_ENTRIES: usize = 20_000;
pub(crate) const MAX_FILES: usize = 2_000;
const MAX_FILE_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

pub(crate) struct Vault {
    root: PathBuf,
    dir: File,
}

#[derive(Default)]
pub(crate) struct MarkdownScan {
    pub files: Vec<(PathBuf, String)>,
    pub scanned_files: i64,
    pub skipped_symlinks: i64,
    pub truncated: bool,
    permission_denied: usize,
    total_bytes: usize,
}

struct DiscoveredNote {
    rel_path: PathBuf,
    mtime_secs: i64,
    mtime_nsecs: i64,
}

#[derive(Default)]
struct WalkState {
    notes: Vec<DiscoveredNote>,
    visited_entries: usize,
    skipped_symlinks: i64,
    permission_denied: usize,
    truncated: bool,
}

#[derive(Clone, Copy)]
struct EntryStat {
    mode: libc::mode_t,
    mtime_secs: i64,
    mtime_nsecs: i64,
}

fn map_vault_io_error(err: io::Error) -> CoreError {
    if err.raw_os_error() == Some(libc::ENOTDIR) {
        return CoreError::Validation(
            "The chosen Obsidian path is not a folder. Choose your Obsidian vault folder in Settings."
                .into(),
        );
    }
    match err.kind() {
        io::ErrorKind::NotFound => CoreError::NotFound(
            "Your Obsidian vault folder could not be found. Choose it again in Settings.".into(),
        ),
        io::ErrorKind::PermissionDenied => CoreError::Io(
            "Kuro Fetch does not have permission to read your Obsidian vault. Allow folder access in System Settings > Privacy & Security, or choose the vault again in Settings."
                .into(),
        ),
        _ => CoreError::Io(
            "Could not read your Obsidian vault folder. Check that the folder is available and try again."
                .into(),
        ),
    }
}

fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

fn open_at(dir: RawFd, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    // SAFETY: the directory descriptor is borrowed and name is NUL-terminated.
    let fd = unsafe {
        libc::openat(
            dir,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | flags,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat transferred ownership of a new descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn stat_at(dir: &File, name: &CStr) -> io::Result<EntryStat> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    // SAFETY: stat points to writable storage and name is a single NUL-terminated component.
    if unsafe {
        libc::fstatat(
            dir.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fstatat initialized stat on success.
    let st = unsafe { stat.assume_init() };
    #[allow(clippy::unnecessary_cast)]
    Ok(EntryStat {
        mode: st.st_mode & libc::S_IFMT,
        mtime_secs: st.st_mtime as i64,
        mtime_nsecs: st.st_mtime_nsec as i64,
    })
}

fn mode_at(dir: &File, name: &CStr) -> io::Result<libc::mode_t> {
    stat_at(dir, name).map(|st| st.mode)
}

struct DirectoryStream(*mut libc::DIR);

impl DirectoryStream {
    fn open(dir: &File) -> io::Result<Self> {
        let fd = dir.try_clone()?;
        // SAFETY: fd is a valid directory descriptor. Ownership transfers on success.
        let stream = unsafe { libc::fdopendir(fd.as_raw_fd()) };
        if stream.is_null() {
            return Err(io::Error::last_os_error());
        }
        let _ = fd.into_raw_fd();
        Ok(Self(stream))
    }

    fn next(&mut self) -> io::Result<Option<&CStr>> {
        #[cfg(target_vendor = "apple")]
        // SAFETY: __error returns this thread's errno pointer.
        let errno = unsafe { libc::__error() };
        #[cfg(any(target_os = "linux", target_os = "hurd"))]
        // SAFETY: __errno_location returns this thread's errno pointer.
        let errno = unsafe { libc::__errno_location() };
        #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "hurd"))]
        // SAFETY: errno is valid thread-local storage. Zero distinguishes EOF from an error.
        unsafe {
            *errno = 0
        };
        // SAFETY: self owns an open stream and the name borrow ends before the next call.
        let entry = unsafe { libc::readdir(self.0) };
        if entry.is_null() {
            #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "hurd"))]
            // SAFETY: errno is still valid for this thread.
            if unsafe { *errno } != 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(None);
        }
        // SAFETY: a successful readdir supplies a NUL-terminated d_name.
        Ok(Some(unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }))
    }
}

impl Drop for DirectoryStream {
    fn drop(&mut self) {
        // SAFETY: the stream owns its descriptor and is closed exactly once.
        unsafe { libc::closedir(self.0) };
    }
}

fn hidden_dir(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".") || name == "node_modules"
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn read_bytes(dir: &File, name: &CStr, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let file = open_at(dir.as_raw_fd(), name, libc::O_NONBLOCK)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if metadata.len() > limit as u64 {
        return Ok((Vec::new(), true));
    }
    let mut bytes = Vec::new();
    (&file).take(limit as u64).read_to_end(&mut bytes)?;
    let grew_past_limit = bytes.len() == limit && file.metadata()?.len() > limit as u64;
    Ok((bytes, grew_past_limit))
}

impl Vault {
    pub(crate) fn open(root: &Path) -> Result<Self, CoreError> {
        let expanded = match root.to_str() {
            Some(raw) => expand_tilde_path(raw)?,
            None => root.to_path_buf(),
        };
        let root = expanded.canonicalize().map_err(map_vault_io_error)?;
        if root.file_name().is_none() {
            return Err(CoreError::Validation(
                "Choose your Obsidian vault folder, not the root drive.".into(),
            ));
        }
        let mut dir =
            open_at(libc::AT_FDCWD, c"/", libc::O_DIRECTORY).map_err(map_vault_io_error)?;
        for part in root.components() {
            if let Component::Normal(name) = part {
                let c_part = c_name(name).map_err(map_vault_io_error)?;
                dir = open_at(dir.as_raw_fd(), &c_part, libc::O_DIRECTORY)
                    .map_err(map_vault_io_error)?;
            }
        }
        Ok(Self { root, dir })
    }

    pub(crate) fn name(&self) -> String {
        self.root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub(crate) fn resolve_obsidian_connector_id(&self) -> Result<String, CoreError> {
        let marker = c".kuro-fetch-vault-id";
        match mode_at(&self.dir, marker) {
            Ok(libc::S_IFREG) => match read_bytes(&self.dir, marker, 128) {
                Ok((bytes, false)) => {
                    if let Ok(slug) = std::str::from_utf8(&bytes) {
                        let id = format!(
                            "obsidian:{}",
                            slug.trim_end_matches(['\r', '\n']).to_ascii_lowercase()
                        );
                        if let Ok(id) = validate_connector_id(&id) {
                            return Ok(id);
                        }
                    }
                }
                Ok((_, true)) => {}
                Err(err) if skipped_entry(&err) => {}
                Err(err) => return Err(map_vault_io_error(err)),
            },
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(map_vault_io_error(err)),
        }
        let hash = stable_id(&format!("obsidian-root:{}", self.root.display()));
        Ok(format!("obsidian:vault-{}", hash.trim_start_matches("wm-")))
    }

    pub(crate) fn scan_markdown(&self) -> Result<MarkdownScan, CoreError> {
        let mut state = WalkState::default();
        collect_notes(&self.dir, Path::new(""), 0, &mut state)?;
        state.notes.sort_by(|left, right| {
            (right.mtime_secs, right.mtime_nsecs)
                .cmp(&(left.mtime_secs, left.mtime_nsecs))
                .then_with(|| left.rel_path.cmp(&right.rel_path))
        });
        let mut truncated = state.truncated;
        if state.notes.len() > MAX_FILES {
            truncated = true;
            state.notes.truncate(MAX_FILES);
        }
        let mut scan = MarkdownScan {
            skipped_symlinks: state.skipped_symlinks,
            truncated,
            permission_denied: state.permission_denied,
            ..Default::default()
        };
        for note in state.notes {
            if scan.total_bytes >= MAX_TOTAL_BYTES {
                scan.truncated = true;
                break;
            }
            scan.scanned_files += 1;
            let remaining = MAX_TOTAL_BYTES - scan.total_bytes;
            match self.read_confined_bytes(&note.rel_path, remaining.min(MAX_FILE_BYTES)) {
                Ok((bytes, file_truncated)) => {
                    scan.total_bytes += bytes.len();
                    scan.truncated |= file_truncated;
                    if !file_truncated && let Ok(text) = String::from_utf8(bytes) {
                        scan.files.push((note.rel_path, text));
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                    scan.permission_denied += 1;
                }
                Err(err) if skipped_entry(&err) => scan.skipped_symlinks += 1,
                Err(err) => return Err(map_vault_io_error(err)),
            }
        }
        if scan.files.is_empty() && scan.permission_denied > 0 {
            return Err(map_vault_io_error(io::Error::from(
                io::ErrorKind::PermissionDenied,
            )));
        }
        Ok(scan)
    }

    fn read_confined_bytes(&self, path: &Path, limit: usize) -> io::Result<(Vec<u8>, bool)> {
        let parts: Vec<_> = path.components().collect();
        let Some((Component::Normal(file), parents)) = parts.split_last() else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid path"));
        };
        if parents.len() > MAX_DEPTH || !is_markdown(path) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid path"));
        }
        let mut dir = self.dir.try_clone()?;
        for part in parents {
            let Component::Normal(name) = part else {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid path"));
            };
            if hidden_dir(name) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "hidden dir"));
            }
            dir = open_at(dir.as_raw_fd(), &c_name(name)?, libc::O_DIRECTORY)?;
        }
        let file = c_name(file)?;
        if mode_at(&dir, &file)? != libc::S_IFREG {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        read_bytes(&dir, &file, limit)
    }

    pub(crate) fn read_confined_markdown_file(&self, relative: &str) -> Result<String, CoreError> {
        let invalid =
            || CoreError::Validation("Choose a Markdown note inside your Obsidian vault.".into());
        let (bytes, truncated) = match self.read_confined_bytes(Path::new(relative), MAX_FILE_BYTES)
        {
            Ok(result) => result,
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                return Err(map_vault_io_error(err));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(CoreError::NotFound(
                    "That Obsidian note could not be found in your vault.".into(),
                ));
            }
            Err(err) if skipped_entry(&err) => return Err(invalid()),
            Err(err) => return Err(map_vault_io_error(err)),
        };
        if truncated {
            return Err(CoreError::Validation(
                "This Obsidian note is too large to import (512 KiB limit).".into(),
            ));
        }
        String::from_utf8(bytes).map_err(|_| {
            CoreError::Validation("This Obsidian note must be saved as UTF-8 text.".into())
        })
    }
}

fn skipped_entry(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOTDIR))
        || matches!(
            err.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
        )
}

fn collect_notes(
    dir: &File,
    relative: &Path,
    depth: usize,
    state: &mut WalkState,
) -> Result<(), CoreError> {
    let mut stream = DirectoryStream::open(dir).map_err(map_vault_io_error)?;
    while state.visited_entries < MAX_ENTRIES {
        let Some(entry) = stream.next().map_err(map_vault_io_error)? else {
            break;
        };
        let name = OsStr::from_bytes(entry.to_bytes());
        if name == "." || name == ".." {
            continue;
        }
        state.visited_entries += 1;
        let path = relative.join(name);
        match stat_at(dir, entry) {
            Ok(st) if st.mode == libc::S_IFDIR && !hidden_dir(name) && depth < MAX_DEPTH => {
                match open_at(dir.as_raw_fd(), entry, libc::O_DIRECTORY) {
                    Ok(child) => collect_notes(&child, &path, depth + 1, state)?,
                    Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                        state.permission_denied += 1;
                    }
                    Err(err) if skipped_entry(&err) => state.skipped_symlinks += 1,
                    Err(err) => return Err(map_vault_io_error(err)),
                }
            }
            Ok(st) if st.mode == libc::S_IFDIR => {
                state.truncated |= !hidden_dir(name);
            }
            Ok(st) if st.mode == libc::S_IFREG && is_markdown(&path) => {
                state.notes.push(DiscoveredNote {
                    rel_path: path,
                    mtime_secs: st.mtime_secs,
                    mtime_nsecs: st.mtime_nsecs,
                });
            }
            Ok(st) if st.mode == libc::S_IFREG => {}
            Ok(_) => {
                state.skipped_symlinks += 1;
            }
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                state.permission_denied += 1;
            }
            Err(err) if skipped_entry(&err) => state.skipped_symlinks += 1,
            Err(err) => return Err(map_vault_io_error(err)),
        }
    }
    state.truncated |= state.visited_entries >= MAX_ENTRIES;
    Ok(())
}
