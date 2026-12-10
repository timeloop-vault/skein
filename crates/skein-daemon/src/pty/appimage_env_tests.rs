//! The `AppImage` runtime's launcher variables (#925) in `apply_env`: always
//! stripped from the inherited env, but an explicit value still wins.

use super::env::{AppliedEnv, apply_env};
use super::probe::ProbeOutcome;
use crate::harness_config::Injection;
use crate::spawn_settings::env_profile::ProfileVar;
use crate::spawn_settings::{EnvProfile, EnvVar, SpawnSettings};
use portable_pty::CommandBuilder;

const VARS: [&str; 4] = ["APPIMAGE", "APPDIR", "OWD", "ARGV0"];

fn probe() -> ProbeOutcome {
    ProbeOutcome::Captured {
        path: std::env::temp_dir().to_string_lossy().into_owned(),
        env: None,
        shell: "/bin/zsh".to_owned(),
        elapsed_ms: 12,
    }
}

fn inherited() -> CommandBuilder {
    let mut builder = CommandBuilder::new("skein-preview");
    for key in VARS {
        builder.env(key, "/inherited");
    }
    builder
}

fn run(builder: &mut CommandBuilder, settings: &SpawnSettings) -> AppliedEnv {
    apply_env(
        builder,
        settings,
        probe(),
        None,
        &Injection::default(),
        None,
    )
}

fn get(builder: &CommandBuilder, key: &str) -> Option<String> {
    builder
        .get_env(key)
        .map(|v| v.to_string_lossy().into_owned())
}

#[test]
fn inherited_appimage_vars_are_stripped_whatever_strip_host_env_says() {
    for strip_host_env in [true, false] {
        let mut builder = inherited();
        let settings = SpawnSettings {
            strip_host_env,
            ..SpawnSettings::default()
        };
        let applied = run(&mut builder, &settings);
        for key in VARS {
            assert_eq!(get(&builder, key), None, "{key} leaked ({strip_host_env})");
            assert!(
                applied.stripped.iter().any(|s| s.eq_ignore_ascii_case(key)),
                "{key} not reported ({strip_host_env})"
            );
        }
    }
}

#[test]
fn login_env_appimage_vars_are_stripped_and_not_reported_as_overlaid() {
    let mut builder = CommandBuilder::new("skein-preview");
    for key in VARS {
        builder.env_remove(key);
    }
    let probe = ProbeOutcome::Captured {
        path: std::env::temp_dir().to_string_lossy().into_owned(),
        env: Some(
            [
                ("APPIMAGE", "/login/app.AppImage"),
                ("APPDIR", "/login/mnt"),
                ("MY_KEY", "secret"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        ),
        shell: "/bin/zsh".to_owned(),
        elapsed_ms: 12,
    };
    let settings = SpawnSettings {
        strip_host_env: false,
        ..SpawnSettings::default()
    };
    let applied = apply_env(
        &mut builder,
        &settings,
        probe,
        None,
        &Injection::default(),
        None,
    );
    for key in ["APPIMAGE", "APPDIR"] {
        assert_eq!(get(&builder, key), None, "{key} leaked");
        assert!(
            applied.stripped.iter().any(|s| s == key),
            "{key} unreported"
        );
        assert!(!applied.login_env_keys.iter().any(|s| s == key));
    }
    assert_eq!(get(&builder, "MY_KEY").as_deref(), Some("secret"));
    assert!(applied.login_env_keys.iter().any(|s| s == "MY_KEY"));
}

#[test]
fn explicit_extra_env_appimage_value_still_wins() {
    let mut builder = inherited();
    let mut settings = SpawnSettings::default();
    settings.extra_env.push(EnvVar {
        key: "APPIMAGE".to_owned(),
        value: "/explicit".to_owned(),
    });
    run(&mut builder, &settings);
    assert_eq!(get(&builder, "APPIMAGE").as_deref(), Some("/explicit"));
    assert_eq!(get(&builder, "APPDIR"), None);
}

#[test]
fn explicit_profile_appimage_value_still_wins() {
    let mut builder = inherited();
    let settings = SpawnSettings {
        env_profiles: vec![EnvProfile {
            name: "p".to_owned(),
            vars: vec![ProfileVar {
                key: "OWD".to_owned(),
                value: "/from-profile".to_owned(),
                unset: false,
            }],
        }],
        active_env_profile: Some("p".to_owned()),
        ..SpawnSettings::default()
    };
    run(&mut builder, &settings);
    assert_eq!(get(&builder, "OWD").as_deref(), Some("/from-profile"));
    assert_eq!(get(&builder, "ARGV0"), None);
}
