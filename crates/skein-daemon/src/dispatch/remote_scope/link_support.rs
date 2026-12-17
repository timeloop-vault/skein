//! Link helpers the remote scope tests share.

use std::path::Path;

/// Unix: a symlink, which must succeed. Windows: a real directory symlink;
/// `false` when it cannot be created (no privilege), and the caller skips.
pub(super) fn make_symlink(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).expect("symlink");
        true
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
}

/// Windows only: a junction through `mklink /J`; `false` when it fails.
#[cfg(windows)]
pub(super) fn make_junction(target: &Path, link: &Path) -> bool {
    std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success())
}
