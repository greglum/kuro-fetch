use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::week_math::stable_id;
use crate::{CoreError, validate_connector_id};

const MAX_DEPTH: usize = 12;
const MAX_ENTRIES: usize = 20_000;
const MAX_FILES: usize = 2_000;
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
    visited_entries: usize,
    total_bytes: usize,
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

fn mode_at(dir: &File, name: &CStr) -> io::Result<libc::mode_t> {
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
    Ok(unsafe { stat.assume_init() }.st_mode & libc::S_IFMT)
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
        let root = root.canonicalize()?;
        if root.file_name().is_none() {
            return Err(CoreError::Validation(
                "select an Obsidian vault directory".into(),
            ));
        }
        let mut dir = open_at(libc::AT_FDCWD, c"/", libc::O_DIRECTORY)?;
        for part in root.components() {
            if let Component::Normal(name) = part {
                dir = open_at(dir.as_raw_fd(), &c_name(name)?, libc::O_DIRECTORY)?;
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
                Err(err) => return Err(err.into()),
            },
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        let hash = stable_id(&format!("obsidian-root:{}", self.root.display()));
        Ok(format!("obsidian:vault-{}", hash.trim_start_matches("wm-")))
    }

    pub(crate) fn scan_markdown(&self) -> Result<MarkdownScan, CoreError> {
        let mut scan = MarkdownScan::default();
        walk(&self.dir, Path::new(""), 0, &mut scan)?;
        scan.files.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(scan)
    }

    pub(crate) fn read_confined_markdown_file(&self, relative: &str) -> Result<String, CoreError> {
        let invalid = || CoreError::Validation("expected a vault-relative Markdown file".into());
        let path = Path::new(relative);
        let parts: Vec<_> = path.components().collect();
        let Some((Component::Normal(file), parents)) = parts.split_last() else {
            return Err(invalid());
        };
        if parents.len() > MAX_DEPTH || !is_markdown(path) {
            return Err(invalid());
        }
        let mut dir = self.dir.try_clone()?;
        for part in parents {
            let Component::Normal(name) = part else {
                return Err(invalid());
            };
            if hidden_dir(name) {
                return Err(invalid());
            }
            dir = open_at(dir.as_raw_fd(), &c_name(name)?, libc::O_DIRECTORY)?;
        }
        let file = c_name(file)?;
        if mode_at(&dir, &file)? != libc::S_IFREG {
            return Err(invalid());
        }
        let (bytes, truncated) = read_bytes(&dir, &file, MAX_FILE_BYTES)?;
        if truncated {
            return Err(CoreError::Validation(
                "Obsidian note exceeds 512 KiB".into(),
            ));
        }
        String::from_utf8(bytes)
            .map_err(|_| CoreError::Validation("Obsidian note must be UTF-8".into()))
    }
}

fn skipped_entry(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOTDIR))
        || matches!(
            err.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
        )
}

fn walk(
    dir: &File,
    relative: &Path,
    depth: usize,
    scan: &mut MarkdownScan,
) -> Result<(), CoreError> {
    let mut stream = DirectoryStream::open(dir)?;
    while scan.visited_entries < MAX_ENTRIES {
        let Some(entry) = stream.next()? else {
            break;
        };
        if scan.scanned_files as usize >= MAX_FILES || scan.total_bytes >= MAX_TOTAL_BYTES {
            scan.truncated = true;
            break;
        }
        let name = OsStr::from_bytes(entry.to_bytes());
        if name == "." || name == ".." {
            continue;
        }
        scan.visited_entries += 1;
        let path = relative.join(name);
        let result = match mode_at(dir, entry) {
            Ok(libc::S_IFDIR) if !hidden_dir(name) && depth < MAX_DEPTH => {
                match open_at(dir.as_raw_fd(), entry, libc::O_DIRECTORY) {
                    Ok(child) => walk(&child, &path, depth + 1, scan)?,
                    Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {}
                    Err(err) if skipped_entry(&err) => scan.skipped_symlinks += 1,
                    Err(err) => return Err(err.into()),
                }
                continue;
            }
            Ok(libc::S_IFDIR) => {
                scan.truncated |= !hidden_dir(name);
                continue;
            }
            Ok(libc::S_IFREG) if is_markdown(&path) => {
                scan.scanned_files += 1;
                let remaining = MAX_TOTAL_BYTES - scan.total_bytes;
                read_bytes(dir, entry, remaining.min(MAX_FILE_BYTES))
            }
            Ok(libc::S_IFREG) => continue,
            Ok(_) => {
                scan.skipped_symlinks += 1;
                continue;
            }
            Err(err) => Err(err),
        };
        match result {
            Ok((bytes, truncated)) => {
                scan.total_bytes += bytes.len();
                scan.truncated |= truncated;
                if !truncated && let Ok(text) = String::from_utf8(bytes) {
                    scan.files.push((path, text));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {}
            Err(err) if skipped_entry(&err) => scan.skipped_symlinks += 1,
            Err(err) => return Err(err.into()),
        }
    }
    scan.truncated |= scan.visited_entries == MAX_ENTRIES;
    Ok(())
}
