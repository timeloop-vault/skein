//! Would Claude Code consider a folder trusted (#1094)? A session started
//! through the ACP adapter never shows the "trust this folder?" dialog, yet
//! runs the folder's hooks, env and MCP servers.
//!
//! Reads Claude Code's own config and writes nothing. The rule was researched
//! against Claude Code 2.1.357. A check stricter than Claude's would lock the
//! user out for good, so where the rule is uncertain any record that covers
//! the folder counts.
//!
//! The config files can hold secrets: their content is never returned or
//! logged.

use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::room_paths::strip_verbatim;

/// The verdict on one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderTrust {
    Trusted,
    Untrusted,
    /// No file says trusted and at least one could not be read or parsed.
    /// The reason names the file, never its content.
    Unreadable(String),
}

/// Shown when a structured start is refused in an untrusted folder.
const UNTRUSTED_MESSAGE: &str = "Claude has not been told to trust this folder. Structured mode \
starts Claude without its trust question, so the folder's hooks, environment settings and MCP \
servers would run unasked. Skein asks here, in this pane, whether to trust the folder. You can \
also switch this harness to the terminal view and accept Claude's own question there.";

impl FolderTrust {
    /// The machine-readable code of the refusal; `None` for a trusted folder.
    pub(crate) fn code(&self) -> Option<&'static str> {
        match self {
            Self::Trusted => None,
            Self::Untrusted => Some("folder_untrusted"),
            Self::Unreadable(_) => Some("folder_trust_unreadable"),
        }
    }

    /// Why a structured start is refused, as `(verdict kind for the log,
    /// message for the user)`; `None` for a trusted folder.
    pub(crate) fn refusal(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Trusted => None,
            Self::Untrusted => Some(("untrusted", UNTRUSTED_MESSAGE.to_owned())),
            Self::Unreadable(reason) => Some((
                "unreadable",
                format!(
                    "Skein could not read Claude's record of trusted folders ({reason}), so it \
                     cannot tell whether this folder is trusted. Structured mode needs that \
                     because it starts Claude without its trust question. You can trust the \
                     folder in Skein from this pane instead."
                ),
            )),
        }
    }
}

/// The non-empty value of `name` in a spawn environment. Windows names
/// ignore case.
fn env_value<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    env.iter()
        .find(|(key, _)| {
            if cfg!(windows) {
                key.eq_ignore_ascii_case(name)
            } else {
                key == name
            }
        })
        .map(|(_, value)| value.as_os_str())
        .filter(|value| !value.is_empty())
}

/// The home directory Node's `os.homedir()` gives a process with the
/// environment `env`; `fallback` when `env` does not name one.
fn session_home(env: &[(OsString, OsString)], fallback: Option<PathBuf>) -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env_value(env, name).map(PathBuf::from).or(fallback)
}

/// [`folder_trust`] for a session about to be spawned in `cwd` with the
/// environment `env`, which decides both the home directory and
/// `CLAUDE_CONFIG_DIR`, as it will for Claude.
pub(crate) fn session_folder_trust(cwd: &Path, env: &[(OsString, OsString)]) -> FolderTrust {
    let config_dir = env_value(env, "CLAUDE_CONFIG_DIR").map(Path::new);
    match session_home(env, skein_harness::home_dir()) {
        Some(home) => folder_trust(cwd, &home, config_dir),
        // A set config dir replaces both home locations.
        None if config_dir.is_some() => folder_trust(cwd, Path::new(""), config_dir),
        None => FolderTrust::Unreadable("no home directory".to_owned()),
    }
}

/// Whether Claude Code, started in `cwd`, would skip its trust dialog.
/// `config_dir` is the session environment's `CLAUDE_CONFIG_DIR`.
pub(crate) fn folder_trust(cwd: &Path, home: &Path, config_dir: Option<&Path>) -> FolderTrust {
    let configs: Vec<_> = config_files(cwd, home, config_dir)
        .iter()
        .filter_map(|file| read_config(file))
        .collect();
    decide(&candidates_on_disk(cwd), &configs)
}

/// The files Claude Code may keep its per-project records in. A set
/// `CLAUDE_CONFIG_DIR` replaces both home locations.
fn config_files(cwd: &Path, home: &Path, config_dir: Option<&Path>) -> [PathBuf; 2] {
    // Claude resolves a relative dir against the session's own folder.
    let set = config_dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| cwd.join(dir));
    let main = set.as_deref().unwrap_or(home).join(".claude.json");
    let other = set
        .unwrap_or_else(|| home.join(".claude"))
        .join(".config.json");
    [main, other]
}

/// `None` for a file that is not there.
fn read_config(file: &Path) -> Option<Result<Value, String>> {
    // Checked first: reading a FIFO or a device may never end. No size cap,
    // Claude's config is legitimately several MB.
    let read = std::fs::metadata(file)
        .and_then(|meta| meta.is_file().then(|| std::fs::read(file)).transpose());
    let bytes = match read {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Some(Err(format!("{}: not a regular file", file.display()))),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return None;
        }
        Err(e) => return Some(Err(format!("{}: {}", file.display(), e.kind()))),
    };
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    Some(serde_json::from_slice(json).map_err(|_| format!("{}: not valid JSON", file.display())))
}

fn decide(candidates: &[PathBuf], configs: &[Result<Value, String>]) -> FolderTrust {
    let wanted: Vec<String> = candidates.iter().map(|p| path_key(p)).collect();
    let trusted = configs
        .iter()
        .flatten()
        .filter_map(|config| config.get("projects")?.as_object())
        .flatten()
        .filter(|(_, entry)| {
            entry.get("hasTrustDialogAccepted").and_then(Value::as_bool) == Some(true)
        })
        .any(|(key, _)| wanted.contains(&path_key(Path::new(key))));
    if trusted {
        return FolderTrust::Trusted;
    }
    match configs.iter().find_map(|c| c.as_ref().err()) {
        Some(reason) => FolderTrust::Unreadable(reason.clone()),
        None => FolderTrust::Untrusted,
    }
}

/// A folder or `projects` key in the one spelling they are compared in.
fn path_key(path: &Path) -> String {
    let lossy = path.to_string_lossy();
    let mut key = strip_verbatim(&lossy).replace('\\', "/");
    let bare_root = key == "/" || key.ends_with(":/");
    if key.ends_with('/') && !bare_root {
        key.pop();
    }
    if cfg!(windows) {
        key.chars().map(fold_case).collect()
    } else {
        key
    }
}

/// `c` in lower case, only where that upper-cases back to `c`. NTFS keeps
/// apart some characters that share a lower case (the Kelvin sign and `K`),
/// and folding those would let one folder pass for another.
fn fold_case(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) if l.to_uppercase().eq([c]) => l,
        _ => c,
    }
}

/// The folders whose record covers `cwd`. Inside a repository: `cwd` up to
/// `git_root`, never above it, plus `main_root` for a linked worktree.
/// Outside one: `cwd` and every ancestor.
fn candidate_folders(
    cwd: &Path,
    git_root: Option<&Path>,
    main_root: Option<&Path>,
) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    for dir in cwd.ancestors().filter(|d| !d.as_os_str().is_empty()) {
        folders.push(dir.to_path_buf());
        if git_root == Some(dir) {
            break;
        }
    }
    folders.extend(main_root.map(Path::to_path_buf));
    folders
}

fn git_root(cwd: &Path) -> Option<&Path> {
    // Not followed: a linked `.git` could open a network share.
    cwd.ancestors()
        .find(|dir| std::fs::symlink_metadata(dir.join(".git")).is_ok())
}

/// Why a folder with a `.git` file is not accepted as a linked worktree.
enum NotLinked {
    Refused(&'static str),
    Io(std::io::Error),
}

impl From<std::io::Error> for NotLinked {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl NotLinked {
    /// No path and no file content. A missing file is the ordinary case (a
    /// submodule has no `commondir`) and is not worth a line.
    fn log(&self) {
        const MESSAGE: &str = "structured: folder trust, not accepted as a linked worktree";
        match self {
            Self::Refused(reason) => tracing::info!(reason, "{MESSAGE}"),
            Self::Io(e) if e.kind() != ErrorKind::NotFound => {
                let reason = "a git file or folder could not be read";
                tracing::info!(reason, kind = %e.kind(), "{MESSAGE}");
            }
            Self::Io(_) => {}
        }
    }
}

/// On Windows, a UNC or device path, in any slash direction. Merely looking
/// one up can send the user's credentials to a remote host.
pub(super) fn is_unc_or_device(path: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let path = path.replace('/', "\\");
    path.starts_with(r"\\") || path.starts_with(r"\??\")
}

/// A path read from one of git's files, refused before any disk access.
fn local_path(path: &str) -> Result<&str, NotLinked> {
    if is_unc_or_device(path) {
        return Err(NotLinked::Refused("path refused"));
    }
    Ok(path)
}

/// Far above any path, so a longer file is not one of git's.
const GIT_FILE_CAP: u64 = 4096;

/// A file of git's that holds one path, without its line ending. The folder
/// may come from an unpacked archive: a FIFO, a device or an endless file is
/// refused rather than read.
fn read_git_line(file: &Path) -> Result<String, NotLinked> {
    if !std::fs::metadata(file)?.is_file() {
        return Err(NotLinked::Refused("not a regular file"));
    }
    let mut text = String::new();
    std::fs::File::open(file)?
        .take(GIT_FILE_CAP + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > GIT_FILE_CAP {
        return Err(NotLinked::Refused("file too long"));
    }
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

/// The folder a file of git's in `dir` points at, resolved.
fn follow_git_file(dir: &Path, name: &str) -> Result<PathBuf, NotLinked> {
    let line = read_git_line(&dir.join(name))?;
    Ok(dunce::canonicalize(dir.join(local_path(&line)?))?)
}

/// Whether `path` is `folder` or lies inside it. Both must be resolved.
fn is_within(path: &Path, folder: &Path) -> bool {
    Path::new(&path_key(path)).starts_with(path_key(folder))
}

/// The main checkout of the linked worktree at `root`, or for a bare
/// repository its git directory. `Ok(None)` when `.git` is not a file.
/// Refused unless that repository's own git directory, outside `root`, lists
/// this worktree: everything inside `root` may be forged, so the entry under
/// `worktrees/` has to be somewhere `root` cannot write, and point back.
fn linked_main_root(root: &Path) -> Result<Option<PathBuf>, NotLinked> {
    let dot_git = root.join(".git");
    // Not through a symlink, which could borrow another worktree's `.git`.
    if !std::fs::symlink_metadata(&dot_git)?.is_file() {
        return Ok(None);
    }
    let pointer = read_git_line(&dot_git)?;
    let Some(admin) = pointer.strip_prefix("gitdir: ") else {
        return Err(NotLinked::Refused("no gitdir line"));
    };
    let admin = dunce::canonicalize(root.join(local_path(admin)?))?;
    let own = dunce::canonicalize(root)?;
    if is_within(&admin, &own) {
        return Err(NotLinked::Refused("admin dir is inside the folder"));
    }
    let common = follow_git_file(&admin, "commondir")?;
    if is_within(&common, &own) {
        return Err(NotLinked::Refused("common dir is inside the folder"));
    }
    if !common.join("HEAD").is_file() || !common.join("objects").is_dir() {
        return Err(NotLinked::Refused("common dir is not a git directory"));
    }
    let listed = admin
        .parent()
        .is_some_and(|dir| path_key(dir) == path_key(&common.join("worktrees")));
    if !listed {
        let reason = "admin dir is not under the common dir's worktrees";
        return Err(NotLinked::Refused(reason));
    }
    let back = follow_git_file(&admin, "gitdir")?;
    if path_key(&back) != path_key(&dunce::canonicalize(&dot_git)?) {
        return Err(NotLinked::Refused("back-pointer names another folder"));
    }
    Ok(if common.file_name() == Some(OsStr::new(".git")) {
        common.parent().map(Path::to_path_buf)
    } else {
        Some(common)
    })
}

/// [`linked_main_root`], logging why one was refused.
fn verified_main_root(root: &Path) -> Option<PathBuf> {
    linked_main_root(root).unwrap_or_else(|why| {
        why.log();
        None
    })
}

/// The folder a "yes" would trust and the roots the inspection needs.
pub(crate) struct TrustRoots {
    pub resolved: PathBuf,
    pub repo_root: Option<PathBuf>,
    pub main_root: Option<PathBuf>,
}

pub(crate) fn trust_roots(cwd: &Path) -> TrustRoots {
    let resolved = dunce::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let repo_root = git_root(&resolved).map(Path::to_path_buf);
    let main_root = repo_root.as_deref().and_then(verified_main_root);
    TrustRoots {
        resolved,
        repo_root,
        main_root,
    }
}

impl TrustRoots {
    pub(crate) fn target(&self) -> &Path {
        self.main_root
            .as_deref()
            .or(self.repo_root.as_deref())
            .unwrap_or(&self.resolved)
    }
}

/// [`path_key`] of every folder whose record would cover `cwd`: what Skein's
/// own trust records (#1120) are matched against.
pub(crate) fn candidate_keys(cwd: &Path) -> Vec<String> {
    candidates_on_disk(cwd)
        .iter()
        .map(|p| path_key(p))
        .collect()
}

/// The key a trusted folder is stored under; see [`candidate_keys`].
pub(crate) fn key_of(folder: &Path) -> String {
    path_key(folder)
}

/// Whether a record for `folder` would cover far too much: a filesystem root,
/// or the home directory of a session with the environment `env`, or the
/// daemon user's `real_home`, or any folder above either. `folder` must be
/// resolved.
pub(crate) fn too_wide_to_trust(
    folder: &Path,
    env: &[(OsString, OsString)],
    real_home: Option<&Path>,
) -> bool {
    if folder.parent().is_none() {
        return true;
    }
    let session = session_home(env, None);
    session.as_deref().into_iter().chain(real_home).any(|home| {
        let home = dunce::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
        is_within(&home, folder)
    })
}

/// The candidates for both the resolved and the given spelling of `cwd`.
fn candidates_on_disk(cwd: &Path) -> Vec<PathBuf> {
    let canonical = dunce::canonicalize(cwd).ok();
    let elsewhere = canonical
        .as_deref()
        .is_some_and(|real| path_key(real) != path_key(cwd));
    let resolved = canonical.unwrap_or_else(|| cwd.to_path_buf());
    let root = git_root(&resolved);
    let main_root = root.and_then(verified_main_root);

    let mut folders = candidate_folders(&resolved, root, main_root.as_deref());
    match root {
        // The given spelling stops at the same root. Walking it by name alone
        // could leave the repository through a symlink and reach its parents.
        Some(root) => {
            let given_root = cwd
                .ancestors()
                .take_while(|dir| dunce::canonicalize(dir).is_ok_and(|d| d.starts_with(root)))
                .last()
                .or_else(|| git_root(cwd));
            folders.extend(candidate_folders(cwd, given_root, None));
        }
        // A link's parents say nothing about the folder it leads to.
        None if elsewhere => folders.push(cwd.to_path_buf()),
        None => folders.extend(candidate_folders(cwd, git_root(cwd), None)),
    }
    folders
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
