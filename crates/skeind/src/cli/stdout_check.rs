//! Whether `skeind pair` can deliver its secret on stdout (#977).
//!
//! A write error is caught where the pairing string is written, but a stdout
//! that was closed before the process started is not an error to Rust: on Unix
//! the runtime reopens a closed fd 1 as `/dev/null` at startup, and on Windows
//! a missing stdout handle makes std's stdout writes succeed as no-ops. Either
//! way the string would be lost with exit code 0 after the pairing was already
//! opened (voiding any earlier one), so `pair` checks this first.

/// True when output written to stdout can reach someone: a terminal, a pipe or
/// a file. False when stdout is closed or discards everything.
#[cfg(unix)]
pub fn stdout_usable() -> bool {
    use std::os::fd::AsFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let stdout = std::io::stdout();
    let Ok(fd) = stdout.as_fd().try_clone_to_owned() else {
        return false;
    };
    let Ok(own) = std::fs::File::from(fd).metadata() else {
        return false;
    };
    if !own.file_type().is_char_device() {
        return true;
    }
    // A character device: unusable only when it is the null device itself.
    std::fs::metadata("/dev/null").map_or(true, |null| own.rdev() != null.rdev())
}

/// True when stdout has a handle. NUL is not detected here.
#[cfg(windows)]
pub fn stdout_usable() -> bool {
    use std::os::windows::io::AsRawHandle;

    let handle = std::io::stdout().as_raw_handle();
    !(handle.is_null() || handle.addr() == usize::MAX)
}

/// Other platforms: assumed usable.
#[cfg(not(any(unix, windows)))]
pub fn stdout_usable() -> bool {
    true
}
