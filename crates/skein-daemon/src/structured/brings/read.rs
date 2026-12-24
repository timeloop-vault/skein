//! Reading a folder that may be hostile (an unpacked archive): no symlink or
//! junction is followed, only regular files are opened, every read and listing
//! is bounded, and everything read goes into the digest. File content is never
//! logged.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::Metadata;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ring::digest::{Context, SHA256};

use super::super::trust::is_unc_or_device;
use crate::room_paths::strip_verbatim;

/// The most of one JSON (or presence-only) file that is read.
pub(super) const FILE_CAP: u64 = 1024 * 1024;
/// The most of one markdown file that is read.
pub(super) const MARKDOWN_CAP: u64 = 64 * 1024;
/// The most entries of one directory that are looked at.
const DIR_CAP: usize = 500;
/// The most directory entries of one inspection, over all directories.
const ENTRY_BUDGET: usize = 5000;

/// One entry of a listed directory.
pub(super) struct Entry {
    pub name: OsString,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
}

pub(super) struct Scan {
    base: PathBuf,
    hash: Context,
    uninspected: Vec<String>,
    entries_left: usize,
}

impl Scan {
    pub(super) fn new(base: PathBuf) -> Self {
        Self {
            base,
            hash: Context::new(&SHA256),
            uninspected: Vec::new(),
            entries_left: ENTRY_BUDGET,
        }
    }

    pub(super) fn finish(self) -> (Vec<String>, [u8; 32]) {
        let mut digest = [0u8; 32];
        digest.copy_from_slice(self.hash.finish().as_ref());
        (self.uninspected, digest)
    }

    /// `path` as shown: relative to the base folder when inside it, in full
    /// when it is that folder or outside it.
    pub(super) fn display(&self, path: &Path) -> String {
        let shown = path
            .strip_prefix(&self.base)
            .ok()
            .filter(|rel| !rel.as_os_str().is_empty())
            .unwrap_or(path);
        let text = shown.to_string_lossy();
        super::clean(&strip_verbatim(&text).replace('\\', "/"))
    }

    fn feed(&mut self, tag: u8, bytes: &[u8]) {
        self.hash.update(&[tag]);
        self.hash.update(&(bytes.len() as u64).to_le_bytes());
        self.hash.update(bytes);
    }

    /// Records that `path` exists (or may) but was not inspected.
    pub(super) fn note(&mut self, path: &Path, why: &str) {
        let line = format!("{}: {why}", self.display(path));
        if !self.uninspected.contains(&line) {
            self.feed(b'u', line.as_bytes());
            self.feed_stat(path);
            self.uninspected.push(line);
        }
    }

    /// The length and modified time of what was not read, so that a later
    /// change to it still changes the digest. A marker when there is none; a
    /// UNC or device path is not looked up at all.
    fn feed_stat(&mut self, path: &Path) {
        let meta = (!is_unc_or_device(&strip_verbatim(&path.to_string_lossy())))
            .then(|| std::fs::symlink_metadata(path).ok())
            .flatten();
        let stat = meta.and_then(|meta| {
            let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            let mut stat = meta.len().to_le_bytes().to_vec();
            stat.extend_from_slice(&since.as_nanos().to_le_bytes());
            Some(stat)
        });
        match stat {
            Some(stat) => self.feed(b's', &stat),
            None => self.feed(b'n', &[]),
        }
    }

    /// Of `path` itself, not of what a link points at. `None` when it is not
    /// there.
    pub(super) fn metadata(&mut self, path: &Path) -> Option<Metadata> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => Some(meta),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => None,
            Err(e) => {
                self.note(path, &e.kind().to_string());
                None
            }
        }
    }

    /// `root` joined with `parts`, when it is there. A directory on the way
    /// that is a link is not entered; the last part is returned as it is.
    pub(super) fn find(&mut self, root: &Path, parts: &[&str]) -> Option<(PathBuf, Metadata)> {
        let (last, dirs) = parts.split_last()?;
        let mut path = root.to_path_buf();
        for part in dirs {
            path.push(part);
            let meta = self.metadata(&path)?;
            if meta.file_type().is_symlink() {
                self.note(&path, "linked directory, not followed");
                return None;
            }
        }
        path.push(last);
        let meta = self.metadata(&path)?;
        Some((path, meta))
    }

    /// At most `cap` bytes of a regular file. A file longer than that is
    /// refused unless `partial` accepts its beginning. The flag says whether
    /// the content was cut.
    pub(super) fn read(
        &mut self,
        path: &Path,
        meta: &Metadata,
        cap: u64,
        partial: bool,
    ) -> Option<(Vec<u8>, bool)> {
        // Checked first: reading a FIFO or a device may never end.
        if !meta.is_file() {
            self.note(path, "not a regular file");
            return None;
        }
        if meta.len() > cap && !partial {
            self.note(path, "too large");
            return None;
        }
        let mut bytes = Vec::new();
        let read =
            std::fs::File::open(path).and_then(|file| file.take(cap + 1).read_to_end(&mut bytes));
        if let Err(e) = read {
            self.note(path, &e.kind().to_string());
            return None;
        }
        let cut = bytes.len() as u64 > cap;
        if cut && !partial {
            self.note(path, "too large");
            return None;
        }
        bytes.truncate(usize::try_from(cap).unwrap_or(usize::MAX));
        let shown = self.display(path);
        self.feed(b'p', shown.as_bytes());
        // The full length, so growth past the cap changes the digest.
        self.hash.update(&meta.len().to_le_bytes());
        self.feed(b'c', &bytes);
        Some((bytes, cut))
    }

    /// The entries of the directory `root`/`parts`, sorted by name. Empty when
    /// there is none.
    pub(super) fn list(&mut self, root: &Path, parts: &[&str]) -> Vec<Entry> {
        let Some((dir, meta)) = self.find(root, parts) else {
            return Vec::new();
        };
        if meta.file_type().is_symlink() {
            self.note(&dir, "linked directory, not followed");
            return Vec::new();
        }
        if !meta.is_dir() {
            return Vec::new();
        }
        self.list_dir(&dir)
    }

    /// [`Scan::list`] for a directory already known not to be a link.
    pub(super) fn list_dir(&mut self, dir: &Path) -> Vec<Entry> {
        let reader = match std::fs::read_dir(dir) {
            Ok(reader) => reader,
            Err(e) => {
                self.note(dir, &e.kind().to_string());
                return Vec::new();
            }
        };
        // Keeps the first names in order, whatever order the system gives.
        let mut names = BTreeSet::new();
        let mut cut = false;
        for entry in reader {
            match entry {
                Ok(entry) => {
                    names.insert(entry.file_name());
                }
                Err(e) => self.note(dir, &e.kind().to_string()),
            }
            if names.len() > DIR_CAP {
                names.pop_last();
                cut = true;
            }
        }
        if names.len() > self.entries_left {
            cut = true;
        }
        let take = names.len().min(self.entries_left);
        self.entries_left -= take;
        if cut {
            self.note(dir, "too many entries");
        }
        let mut entries = Vec::with_capacity(take);
        for name in names.into_iter().take(take) {
            let path = dir.join(&name);
            if let Some(meta) = self.metadata(&path) {
                let is_symlink = meta.file_type().is_symlink();
                entries.push(Entry {
                    name,
                    path,
                    is_dir: meta.is_dir(),
                    is_symlink,
                });
            }
        }
        entries
    }
}
