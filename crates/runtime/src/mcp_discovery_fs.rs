//! Config reads confined to the user home: no symlink below it is ever followed.

use std::path::Path;

/// Opens `home` as given (it may sit behind `/var` -> `/private/var`), then walks `relative` one
/// `openat` at a time. Type and size checks use the descriptor that is read, so nothing can be
/// swapped between check and use.
#[cfg(unix)]
pub(super) fn read_confined(home: &Path, relative: &str, max_bytes: u64) -> Option<Vec<u8>> {
    use std::ffi::CString;
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;

    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(home)
        .ok()?;
    let mut current = OwnedFd::from(root);
    let mut segments = relative.split('/').peekable();
    while let Some(segment) = segments.next() {
        // Nonblocking so a FIFO in place of the file cannot hang the open.
        let kind = match segments.peek() {
            Some(_) => libc::O_DIRECTORY,
            None => libc::O_NONBLOCK,
        };
        let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | kind;
        let name = CString::new(segment).ok()?;
        // SAFETY: `current` is open and `name` is NUL-terminated for the duration of the call.
        let fd = unsafe { libc::openat(current.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return None;
        }
        // SAFETY: `fd` was just opened and has no other owner.
        current = unsafe { OwnedFd::from_raw_fd(fd) };
    }
    let file = File::from(current);
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max_bytes).then_some(bytes)
}

/// Without `openat` there is no confined read, so nothing is discovered.
#[cfg(not(unix))]
pub(super) fn read_confined(_home: &Path, _relative: &str, _max_bytes: u64) -> Option<Vec<u8>> {
    None
}
