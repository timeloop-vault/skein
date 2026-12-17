//! Emits `SKEIN_VERSION` / `SKEIN_COMMIT` with exactly the rules of the app's
//! `app/src-tauri/build.rs`, so a skeind and an app built in one run report
//! the same build: `SKEIN_BUILD_VERSION` / `SKEIN_BUILD_COMMIT` when CI sets
//! them (release.yml), else git (`<nearest tag>-dev+<sha>`), else `0.0.0-dev`
//! with no commit. Keep the two files in step.
//!
//! Also emits `SKEIN_UPDATE_PUBKEY` (#994), the public key `skeind update`
//! verifies a host package against: `SKEIN_BUILD_UPDATE_PUBKEY` when set (a
//! test build embedding a throwaway key), else the app's
//! `plugins.updater.pubkey` from `app/src-tauri/tauri.conf.json`, else empty.
//! There is no run-time override.

fn main() {
    emit_build_info();
    emit_update_pubkey();
}

/// Never fails the build: a missing or unreadable config embeds an empty key,
/// which `skeind update` reports as "no key" rather than trusting anything.
fn emit_update_pubkey() {
    let key = non_empty_env("SKEIN_BUILD_UPDATE_PUBKEY").unwrap_or_else(|| {
        let base = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let conf = std::path::Path::new(&base).join("../../app/src-tauri/tauri.conf.json");
        println!("cargo:rerun-if-changed={}", conf.display());
        std::fs::read_to_string(&conf)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|v| {
                v["plugins"]["updater"]["pubkey"]
                    .as_str()
                    .map(str::to_string)
            })
            .unwrap_or_default()
    });
    println!("cargo:rustc-env=SKEIN_UPDATE_PUBKEY={key}");
}

/// Run git from the manifest dir with every repo-redirecting variable
/// removed: the pre-commit hook exports `GIT_DIR` / `GIT_INDEX_FILE`, and a
/// bare git would then act on whatever repository the hook is running for.
fn git(args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args);
    if let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") {
        cmd.current_dir(dir);
    }
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
    ] {
        cmd.env_remove(var);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    Some(text)
}

fn non_empty_env(name: &str) -> Option<String> {
    println!("cargo:rerun-if-env-changed={name}");
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Never fails the build: any git problem degrades to `0.0.0-dev`, no commit.
fn emit_build_info() {
    let override_version = non_empty_env("SKEIN_BUILD_VERSION");
    let override_commit = non_empty_env("SKEIN_BUILD_COMMIT");

    let sha = git(&["rev-parse", "--short=7", "HEAD"]).filter(|s| !s.is_empty());
    let commit = override_commit.or_else(|| sha.clone()).unwrap_or_default();

    let version = override_version.unwrap_or_else(|| {
        if sha.is_none() {
            return "0.0.0-dev".to_string();
        }
        let tag = git(&["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*"])
            .map(|t| t.trim_start_matches('v').to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "0.0.0".to_string());
        match &sha {
            Some(sha) => format!("{tag}-dev+{sha}"),
            None => format!("{tag}-dev"),
        }
    });

    println!("cargo:rustc-env=SKEIN_VERSION={version}");
    println!("cargo:rustc-env=SKEIN_COMMIT={commit}");

    // Rerun when HEAD moves: HEAD itself, the branch ref it points at,
    // packed refs and the tags dir.
    let base = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let mut watch = vec!["HEAD".to_string()];
    if let Some(sym) = git(&["symbolic-ref", "-q", "HEAD"]).filter(|s| !s.is_empty()) {
        watch.push(sym);
    }
    watch.push("packed-refs".to_string());
    watch.push("refs/tags".to_string());
    for name in watch {
        if let Some(p) = git(&["rev-parse", "--git-path", &name]).filter(|p| !p.is_empty()) {
            let path = std::path::Path::new(&base).join(p);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}
