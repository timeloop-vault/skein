use std::collections::HashMap;
use std::ffi::OsString;

use super::structured_claude_env;
use crate::agent_endpoint::HarnessIdentity;
use crate::harness_config::HarnessConfig;
use crate::spawn_settings::{EnvVar, SpawnSettings};

fn identity() -> HarnessIdentity {
    HarnessIdentity {
        url: "http://127.0.0.1:51234/mcp".to_owned(),
        token: "deadbeef".to_owned(),
        room_id: "s_7f2".to_owned(),
        harness_id: "h_a91".to_owned(),
    }
}

/// A resource dir whose Claude plugin manifest exists.
fn bundle() -> (tempfile::TempDir, HarnessConfig) {
    let dir = tempfile::tempdir().expect("tempdir");
    let manifest = dir
        .path()
        .join("harness-config/claude-plugin/.claude-plugin/plugin.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(&manifest, "{}").unwrap();
    let config = HarnessConfig::resolve(dir.path());
    (dir, config)
}

fn map(env: &[(OsString, OsString)]) -> HashMap<String, String> {
    env.iter()
        .map(|(k, v)| {
            (
                k.to_string_lossy().to_uppercase(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect()
}

fn extra(key: &str, value: &str) -> EnvVar {
    EnvVar {
        key: key.into(),
        value: value.into(),
    }
}

#[test]
fn identity_variables_and_the_plugin_dir_come_with_injection_on() {
    let (_tmp, config) = bundle();
    let out = structured_claude_env(
        "adapter",
        &SpawnSettings::default(),
        Some(&identity()),
        Some(&config),
        None,
    );
    let env = map(&out.env);
    assert_eq!(env["SKEIN_REVIEW_URL"], "http://127.0.0.1:51234/mcp");
    assert_eq!(env["SKEIN_REVIEW_TOKEN"], "deadbeef");
    assert_eq!(env["SKEIN_ROOM_ID"], "s_7f2");
    assert_eq!(env["SKEIN_HARNESS_ID"], "h_a91");
    assert_eq!(env["SKEIN_VERSION"], crate::build_info::version());
    assert_eq!(out.plugin_dir.as_deref(), config.claude_plugin_dir());
    assert!(out.plugin_dir.is_some());
}

#[test]
fn plugin_dir_follows_the_injection_setting_and_the_identity() {
    let (_tmp, config) = bundle();
    let off = SpawnSettings {
        inject_claude_plugin: false,
        ..SpawnSettings::default()
    };
    let out = structured_claude_env("a", &off, Some(&identity()), Some(&config), None);
    assert!(out.plugin_dir.is_none());
    assert!(map(&out.env).contains_key("SKEIN_REVIEW_TOKEN"));

    // No endpoint: no identity, no injection, and no stale outer variables.
    let out = structured_claude_env("a", &SpawnSettings::default(), None, Some(&config), None);
    assert!(out.plugin_dir.is_none());
    assert!(!map(&out.env).contains_key("SKEIN_REVIEW_TOKEN"));

    // No bundle found.
    let out = structured_claude_env(
        "a",
        &SpawnSettings::default(),
        Some(&identity()),
        None,
        None,
    );
    assert!(out.plugin_dir.is_none());
}

#[test]
fn terminal_only_and_nested_session_variables_are_gone() {
    let settings = SpawnSettings {
        extra_env: vec![
            extra("CLAUDE_CODE_CHILD_SESSION", "1"),
            extra("KEEP_ME", "yes"),
        ],
        ..SpawnSettings::default()
    };
    let out = structured_claude_env("a", &settings, Some(&identity()), None, None);
    let env = map(&out.env);
    for gone in ["TERM", "COLORTERM", "CLAUDE_CODE_CHILD_SESSION"] {
        assert!(!env.contains_key(gone), "{gone} must not reach the adapter");
    }
    assert_eq!(env["KEEP_ME"], "yes");
    assert!(env.contains_key("PATH"));
}
