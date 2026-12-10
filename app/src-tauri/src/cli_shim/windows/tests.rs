use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use super::*;

/// An in-memory user PATH that counts what happens to it.
#[derive(Default)]
struct Fake {
    path: RefCell<Option<UserPath>>,
    writes: Cell<u32>,
    broadcasts: Cell<u32>,
    fail_read: bool,
}

impl Fake {
    fn with(value: &str, expand: bool) -> Self {
        let fake = Self::default();
        *fake.path.borrow_mut() = Some(UserPath {
            value: value.to_owned(),
            expand,
        });
        fake
    }

    fn value(&self) -> Option<String> {
        self.path.borrow().as_ref().map(|p| p.value.clone())
    }
}

impl UserPathStore for Fake {
    fn read(&self) -> Result<Option<UserPath>, String> {
        if self.fail_read {
            return Err("not a string value".to_owned());
        }
        Ok(self.path.borrow().clone())
    }

    fn write(&self, path: &UserPath) -> Result<(), String> {
        self.writes.set(self.writes.get() + 1);
        *self.path.borrow_mut() = Some(path.clone());
        Ok(())
    }

    fn broadcast(&self) -> bool {
        self.broadcasts.set(self.broadcasts.get() + 1);
        true
    }
}

const DIR: &str = r"C:\Users\me\AppData\Local\app\bin";

#[test]
fn the_marker_is_the_second_line_status_checks() {
    let script = cmd_script("skein", r"C:\Skein\skein-app.exe", &[]);
    assert_eq!(script.lines().nth(1), Some(MARKER));
    assert_eq!(script.lines().next(), Some("@echo off"));
}

#[test]
fn the_script_is_crlf_throughout() {
    let script = cmd_script("skein", r"C:\Skein\skein-app.exe", &[]);
    assert!(script.ends_with("\r\n"));
    assert_eq!(script.matches('\n').count(), script.matches("\r\n").count());
}

#[test]
fn the_exe_is_quoted_and_percent_is_escaped() {
    let script = cmd_script("skein-dev", r"C:\Program Files\100%\skein-app.exe", &[]);
    assert!(script.contains(r#"start "" "C:\Program Files\100%%\skein-app.exe" "%target%""#));
    assert!(script.contains("\r\nstart \"\" \"C:\\Program Files\\100%%\\skein-app.exe\"\r\n"));
    assert!(!script.contains("100%\\"));
    assert!(script.contains(r#"echo skein-dev: no such file or directory: "%~1" 1>&2"#));
    assert!(script.contains("rem skein-dev [path] opens a folder"));
}

#[test]
fn an_exe_path_with_parens_and_percent_is_embedded_escaped_and_quoted() {
    let script = cmd_script("skein", r"C:\Apps (x86)\a)b%PATH%\skein-app.exe", &[]);
    let exe = r#""C:\Apps (x86)\a)b%%PATH%%\skein-app.exe""#;
    assert!(script.contains(&format!("start \"\" {exe} \"%target%\"\r\n")));
    assert!(script.contains(&format!("\r\nstart \"\" {exe}\r\n")));
    // Nothing derived from the user or the exe sits in a parenthesised block.
    assert!(!script.lines().any(|l| l.trim_end().ends_with('(')));
}

#[test]
fn a_profile_prefix_becomes_a_variable_the_script_expands() {
    let env = [
        ("LOCALAPPDATA", r"C:\Users\Ståle\AppData\Local"),
        ("APPDATA", r"C:\Users\Ståle\AppData\Roaming"),
        ("USERPROFILE", r"C:\Users\Ståle\"),
    ];
    let table = [
        (
            r"C:\Users\Ståle\AppData\Local\Skein\skein-app.exe",
            r"%LOCALAPPDATA%\Skein\skein-app.exe",
        ),
        (
            r"c:\users\Ståle\AppData\Roaming\x%y\a.exe",
            r"%APPDATA%\x%%y\a.exe",
        ),
        // Case differs.
        (
            r"C:\USERS\Ståle\APPDATA\LOCAL\a.exe",
            r"%LOCALAPPDATA%\a.exe",
        ),
        // Only the profile matches; the trailing `\` of the value is ignored.
        (r"C:\Users\Ståle\tools\a.exe", r"%USERPROFILE%\tools\a.exe"),
        // No match: left as it is, `%` doubled.
        (r"D:\Skein 100%\a.exe", r"D:\Skein 100%%\a.exe"),
        // A prefix that is not a whole component does not match.
        (
            r"C:\Users\Ståle\AppData\LocalX\a.exe",
            r"%USERPROFILE%\AppData\LocalX\a.exe",
        ),
        (r"C:\Users\Ståle2\a.exe", r"C:\Users\Ståle2\a.exe"),
    ];
    for (exe, want) in table {
        assert_eq!(exe_for_script(exe, &env), want, "exe {exe}");
    }
    assert_eq!(exe_for_script(r"C:\a\b.exe", &[]), r"C:\a\b.exe");
    let script = cmd_script("skein", r"C:\Users\Ståle\AppData\Local\a.exe", &env);
    assert!(script.contains(r#"start "" "%LOCALAPPDATA%\a.exe" "%target%""#));
}

#[test]
fn an_unreadable_path_changes_nothing_on_install() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    let store = Fake {
        fail_read: true,
        ..Fake::default()
    };
    assert!(install(&store, &dir, &file, "s").is_err());
    assert!(!file.exists());
    assert_eq!((store.writes.get(), store.broadcasts.get()), (0, 0));
}

#[test]
fn an_unreadable_path_changes_nothing_on_uninstall() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    install(
        &Fake::default(),
        &dir,
        &file,
        &cmd_script("skein", "x.exe", &[]),
    )
    .unwrap();
    let store = Fake {
        fail_read: true,
        ..Fake::default()
    };
    assert!(uninstall(&store, &dir, &file).is_err());
    assert!(file.exists());
    assert_eq!((store.writes.get(), store.broadcasts.get()), (0, 0));
}

#[test]
fn uninstall_reports_whether_it_removed_anything() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    let store = Fake::default();
    install(&store, &dir, &file, &cmd_script("skein", "x.exe", &[])).unwrap();
    assert!(uninstall(&store, &dir, &file).unwrap());
    assert!(!uninstall(&store, &dir, &file).unwrap());
}

/// Run the generated script for real against a stub binary.
mod run {
    use std::path::Path;
    use std::process::Command;
    use std::time::Duration;

    use super::*;

    struct Rig {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        shim: PathBuf,
        record: PathBuf,
    }

    fn rig() -> Rig {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().to_path_buf();
        let stub = root.join("fake-skein-app.cmd");
        // Overwrite then rename, so a reader never sees half a record.
        std::fs::write(
            &stub,
            "@echo off\r\n>\"%~dp0argv.tmp\" echo(%*\r\nmove /y \"%~dp0argv.tmp\" \"%~dp0argv.txt\" >nul\r\n",
        )
        .unwrap();
        // The stub is a .cmd, and `start` hands a .cmd to `cmd /c`, whose
        // quote rule mangles a command line with two quoted parts (a real
        // exe is unaffected). `call` runs the stub in-process, no window.
        let script =
            cmd_script("skein-dev", &stub.to_string_lossy(), &[]).replace("start \"\"", "call");
        let shim = root.join("skein-dev.cmd");
        std::fs::write(&shim, script).unwrap();
        Rig {
            record: root.join("argv.txt"),
            _tmp: tmp,
            root,
            shim,
        }
    }

    impl Rig {
        fn run(&self, args: &[&str], cwd: &Path) -> std::process::ExitStatus {
            let _ = std::fs::remove_file(&self.record);
            Command::new("cmd")
                .args(["/d", "/c"])
                .arg(&self.shim)
                .args(args)
                .current_dir(cwd)
                .status()
                .unwrap()
        }

        fn recorded(&self) -> String {
            for _ in 0..250 {
                if let Ok(text) = std::fs::read_to_string(&self.record) {
                    return text.trim().to_owned();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("the stub binary never ran");
        }

        /// The one quoted argument the stub got, canonicalized.
        fn recorded_path(&self) -> PathBuf {
            let text = self.recorded();
            let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
            dunce::canonicalize(inner.unwrap_or_else(|| panic!("not one quoted arg: {text}")))
                .unwrap()
        }
    }

    #[test]
    fn a_relative_dir_reaches_the_binary_absolute() {
        let rig = rig();
        let target = rig.root.join("a repo");
        std::fs::create_dir_all(target.join("src")).unwrap();
        assert!(rig.run(&["src"], &target).success());
        assert_eq!(
            rig.recorded_path(),
            dunce::canonicalize(target.join("src")).unwrap()
        );
    }

    #[test]
    fn an_awkward_dir_name_round_trips() {
        let rig = rig();
        let target = rig.root.join("a (b) & c");
        std::fs::create_dir(&target).unwrap();
        assert!(rig.run(&["a (b) & c"], &rig.root).success());
        assert_eq!(rig.recorded_path(), dunce::canonicalize(&target).unwrap());
    }

    #[test]
    fn a_trailing_backslash_never_reaches_the_binary_inside_quotes() {
        use std::os::windows::process::CommandExt;

        let rig = rig();
        let target = rig.root.join("sub");
        std::fs::create_dir(&target).unwrap();
        let _ = std::fs::remove_file(&rig.record);
        let status = Command::new("cmd")
            .args(["/d", "/c"])
            .arg(&rig.shim)
            .raw_arg(r"sub\")
            .current_dir(&rig.root)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(rig.recorded().ends_with(r#"\sub\.""#), "{}", rig.recorded());
        assert_eq!(rig.recorded_path(), dunce::canonicalize(&target).unwrap());
    }

    #[test]
    fn no_argument_passes_no_path() {
        let rig = rig();
        assert!(rig.run(&[], &rig.root).success());
        assert_eq!(rig.recorded(), "");
    }

    #[test]
    fn a_missing_path_exits_1_and_never_starts_the_binary() {
        let rig = rig();
        let status = rig.run(&["no such (dir)"], &rig.root);
        assert_eq!(status.code(), Some(1));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!rig.record.exists());
    }
}

#[test]
fn path_with_appends_once() {
    let table = [
        ("", Some(DIR.to_owned())),
        (";", Some(DIR.to_owned())),
        (r"C:\a", Some(format!(r"C:\a;{DIR}"))),
        (r"C:\a;", Some(format!(r"C:\a;{DIR}"))),
        (r"C:\a;;C:\b", Some(format!(r"C:\a;;C:\b;{DIR}"))),
        (
            r"%SystemRoot%;C:\a",
            Some(format!(r"%SystemRoot%;C:\a;{DIR}")),
        ),
        (&format!(r"C:\a;{DIR}"), None),
        (&format!("{DIR}\\"), None),
        (&format!(r#"C:\a;"{DIR}""#), None),
        (&DIR.to_uppercase(), None),
        // A prefix of another entry is not the entry.
        (&format!("{DIR}2"), Some(format!("{DIR}2;{DIR}"))),
    ];
    for (value, want) in table {
        assert_eq!(path_with(value, DIR), want, "value {value:?}");
    }
}

#[test]
fn path_without_removes_only_that_entry() {
    let table = [
        ("", None),
        (r"C:\a;C:\b", None),
        (DIR, Some(String::new())),
        (&format!(r"C:\a;{DIR}"), Some(r"C:\a".to_owned())),
        (&format!(r"{DIR};C:\a"), Some(r"C:\a".to_owned())),
        (&format!(r"C:\a;{DIR};C:\b"), Some(r"C:\a;C:\b".to_owned())),
        (
            &format!("C:\\a;{DIR}\\;C:\\b"),
            Some(r"C:\a;C:\b".to_owned()),
        ),
        (&format!(r#"C:\a;"{DIR}""#), Some(r"C:\a".to_owned())),
        (
            &format!(r"C:\a;{};C:\b", DIR.to_uppercase()),
            Some(r"C:\a;C:\b".to_owned()),
        ),
        // Everything else, odd entries included, stays as it was.
        (
            &format!(r"%SystemRoot%;;C:\a;{DIR}"),
            Some(r"%SystemRoot%;;C:\a".to_owned()),
        ),
        (&format!("C:\\a;{DIR};{DIR}"), Some(r"C:\a".to_owned())),
    ];
    for (value, want) in table {
        assert_eq!(path_without(value, DIR), want, "value {value:?}");
    }
}

#[test]
fn install_writes_the_file_adds_the_entry_and_broadcasts_once() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    let store = Fake::with(r"C:\a", true);

    install(&store, &dir, &file, "script").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "script");
    assert_eq!(
        store.value().unwrap(),
        format!(r"C:\a;{}", dir.to_string_lossy())
    );
    assert_eq!((store.writes.get(), store.broadcasts.get()), (1, 1));

    // Again: the file is rewritten, the PATH is not touched.
    install(&store, &dir, &file, "newer").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "newer");
    assert_eq!((store.writes.get(), store.broadcasts.get()), (1, 1));
    assert_eq!(on_path(&store, &dir), Some(true));
}

#[test]
fn install_creates_an_absent_path_as_expandable_and_keeps_the_type() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");

    let absent = Fake::default();
    install(&absent, &dir, &file, "s").unwrap();
    let written = absent.path.borrow().clone().unwrap();
    assert_eq!(written.value, dir.to_string_lossy());
    assert!(written.expand);

    let plain = Fake::with(r"C:\a", false);
    install(&plain, &dir, &file, "s").unwrap();
    assert!(!plain.path.borrow().as_ref().unwrap().expand);
}

#[test]
fn uninstall_removes_our_file_entry_and_empty_folder() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    let store = Fake::with(r"C:\a", true);
    install(&store, &dir, &file, &cmd_script("skein", "x.exe", &[])).unwrap();

    uninstall(&store, &dir, &file).unwrap();
    assert!(!file.exists());
    assert!(!dir.exists());
    assert_eq!(store.value().as_deref(), Some(r"C:\a"));
    assert_eq!((store.writes.get(), store.broadcasts.get()), (2, 2));
    assert_eq!(on_path(&store, &dir), Some(false));

    // Nothing left to do: no further write or broadcast.
    uninstall(&store, &dir, &file).unwrap();
    assert_eq!((store.writes.get(), store.broadcasts.get()), (2, 2));
}

#[test]
fn uninstall_keeps_a_folder_with_other_files() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir = tmp.path().join("bin");
    let file = dir.join("skein.cmd");
    let store = Fake::default();
    install(&store, &dir, &file, &cmd_script("skein", "x.exe", &[])).unwrap();
    std::fs::write(dir.join("other.txt"), "x").unwrap();

    uninstall(&store, &dir, &file).unwrap();
    assert!(!file.exists());
    assert!(dir.join("other.txt").exists());
}

#[test]
fn uninstall_leaves_a_foreign_file_and_the_path_alone() {
    let tmp = tempfile::TempDir::new().unwrap();
    let dir: PathBuf = tmp.path().join("bin");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("skein.cmd");
    std::fs::write(&file, "@echo off\r\nrem mine\r\n").unwrap();
    let store = Fake::with(&dir.to_string_lossy(), true);

    uninstall(&store, &dir, &file).unwrap();
    assert!(file.exists());
    assert_eq!((store.writes.get(), store.broadcasts.get()), (0, 0));
    assert_eq!(on_path(&store, &dir), Some(true));
}

#[test]
fn an_absent_path_value_reads_as_not_on_path() {
    let store = Fake::default();
    assert_eq!(on_path(&store, Path::new(DIR)), Some(false));
}
