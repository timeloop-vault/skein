//! The fixture, and two smoke tests; the rest is in `tests/`, by concern.
//!
//! `.mcp.json` is looked for in every ancestor, so the fixture stops that walk
//! at its temp dir.

mod digest;
mod markdown;
mod mcp;
mod safety;
mod settings;

use std::fs;
use std::path::{Path, PathBuf};

use skein_proto::folder_trust::{BringsItem, BringsKind};
use tempfile::TempDir;

use super::{Inspection, inspect_folder_below};
use crate::room_paths::strip_verbatim;

/// A temp dir in its resolved spelling, with the inspected folder below it.
struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    work: PathBuf,
}

/// An item as `(label, detail, source)`.
type Row = (String, Option<String>, String);

fn row(label: &str, detail: Option<&str>, source: &str) -> Row {
    (
        label.to_owned(),
        detail.map(str::to_owned),
        source.to_owned(),
    )
}

/// How an item of a file outside the inspected folder names it.
fn shown(path: &Path) -> String {
    strip_verbatim(&path.to_string_lossy()).replace('\\', "/")
}

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        Self {
            _tmp: tmp,
            root,
            work,
        }
    }

    /// Writes `rel` below the inspected folder.
    fn write(&self, rel: &str, text: &str) {
        write(&self.work.join(rel), text);
    }

    fn settings(&self, json: &str) {
        self.write(".claude/settings.json", json);
    }

    fn inspect(&self) -> Inspection {
        self.inspect_at(&self.work, None, None)
    }

    /// [`super::inspect_folder`], reading nothing above the temp dir.
    fn inspect_at(
        &self,
        cwd: &Path,
        repo_root: Option<&Path>,
        main_root: Option<&Path>,
    ) -> Inspection {
        inspect_folder_below(cwd, repo_root, main_root, Some(&self.root))
    }

    /// The items of one kind, sorted.
    // A method so that call sites read as asking the fixture.
    #[allow(clippy::unused_self)]
    fn rows(&self, inspection: &Inspection, kind: &BringsKind) -> Vec<Row> {
        let mut rows: Vec<Row> = items(inspection, kind)
            .iter()
            .map(|i| (i.label.clone(), i.detail.clone(), i.source.clone()))
            .collect();
        rows.sort();
        rows
    }
}

fn items<'a>(inspection: &'a Inspection, kind: &BringsKind) -> &'a [BringsItem] {
    inspection
        .groups
        .iter()
        .find(|g| g.kind == *kind)
        .map_or(&[], |g| g.items.as_slice())
}

#[test]
fn lists_what_a_folder_brings_without_env_values() {
    let f = Fixture::new();
    f.settings(r#"{"env":{"TOKEN":"s3cret"},"hooks":{"Stop":[{"hooks":[{"command":"run me"}]}]}}"#);
    f.write(
        ".claude/commands/go.md",
        "--- \nallowed-tools: Bash\n---\nbody\n",
    );

    let first = f.inspect();
    let kinds: Vec<_> = first.groups.iter().map(|g| g.kind.clone()).collect();
    assert_eq!(
        kinds,
        [BringsKind::Hooks, BringsKind::Env, BringsKind::PreApproved]
    );
    assert!(!format!("{:?}", first.groups).contains("s3cret"));
    assert_eq!(first.digest, f.inspect().digest);

    f.settings("not json");
    let second = f.inspect();
    assert_ne!(first.digest, second.digest);
    assert_eq!(
        second.uninspected,
        [".claude/settings.json: not valid JSON"]
    );
}

#[test]
fn an_uninspected_file_still_changes_the_digest() {
    let f = Fixture::new();
    let settings = f.work.join(".claude/settings.json");
    fs::create_dir_all(f.work.join(".claude")).unwrap();
    fs::write(&settings, vec![b' '; 1024 * 1024 + 1]).unwrap();

    let first = f.inspect();
    assert_eq!(first.uninspected, [".claude/settings.json: too large"]);
    assert_eq!(first.digest, f.inspect().digest);

    fs::write(&settings, vec![b' '; 1024 * 1024 + 2]).unwrap();
    assert_ne!(first.digest, f.inspect().digest);
}
