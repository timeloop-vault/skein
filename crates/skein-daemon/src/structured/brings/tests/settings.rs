//! What each key family of the settings files yields.

use serde_json::json;
use skein_proto::folder_trust::BringsKind;

use super::{Fixture, row, shown, write};

const SHARED: &str = ".claude/settings.json";
const LOCAL: &str = ".claude/settings.local.json";
const UNKNOWN: &str = "unrecognised shape";

#[test]
fn hooks_are_labelled_by_event_and_matcher() {
    let f = Fixture::new();
    f.settings(
        &json!({ "hooks": {
            "PreToolUse": [
                { "matcher": "Bash", "hooks": [
                    { "type": "command", "command": "check", "args": ["-x", 3] },
                    { "type": "http", "url": "https://example.invalid/h" },
                ] },
                { "matcher": "", "hooks": [{ "type": "prompt", "prompt": "p" }] },
            ],
            "Stop": [{ "hooks": [{ "other": 1 }] }],
        } })
        .to_string(),
    );
    let found = f.inspect();
    assert_eq!(
        f.rows(&found, &BringsKind::Hooks),
        [
            row("PreToolUse", Some("prompt hook"), SHARED),
            row("PreToolUse (Bash)", Some("check -x 3"), SHARED),
            row(
                "PreToolUse (Bash)",
                Some("https://example.invalid/h"),
                SHARED
            ),
            row("Stop", Some(UNKNOWN), SHARED),
        ]
    );
}

#[test]
fn an_unwalkable_hooks_shape_is_still_listed() {
    for (hooks, label) in [
        (json!("run"), "hooks"),
        (json!([]), "hooks"),
        (json!({ "Stop": "run" }), "Stop"),
        (json!({ "Stop": [{ "matcher": "m" }] }), "Stop (m)"),
        (json!({ "Stop": ["run"] }), "Stop"),
    ] {
        let f = Fixture::new();
        f.settings(&json!({ "hooks": hooks }).to_string());
        assert_eq!(
            f.rows(&f.inspect(), &BringsKind::Hooks),
            [row(label, Some(UNKNOWN), SHARED)],
            "{hooks}"
        );
    }
}

#[test]
fn every_helper_key_names_its_command() {
    for key in [
        "apiKeyHelper",
        "awsAuthRefresh",
        "awsCredentialExport",
        "gcpAuthRefresh",
        "otelHeadersHelper",
        "proxyAuthHelper",
        "statusLine",
        "subagentStatusLine",
        "fileSuggestion",
    ] {
        for (value, detail) in [
            (json!("get it"), "get it"),
            (json!({ "command": "get", "args": ["it"] }), "get it"),
            (json!({ "type": "command" }), UNKNOWN),
            (json!(7), UNKNOWN),
        ] {
            let f = Fixture::new();
            f.settings(&json!({ key: value }).to_string());
            assert_eq!(
                f.rows(&f.inspect(), &BringsKind::Helpers),
                [row(key, Some(detail), SHARED)],
                "{key}: {value}"
            );
        }
    }
}

#[test]
fn env_is_listed_by_name() {
    let f = Fixture::new();
    f.settings(r#"{"env":{"B":"1","A":2}}"#);
    f.write(LOCAL, r#"{"env":"A=1"}"#);
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::Env),
        [
            row("A", None, SHARED),
            row("B", None, SHARED),
            row("env", Some(UNKNOWN), LOCAL),
        ]
    );
}

#[test]
fn permissions_are_pre_approved() {
    let f = Fixture::new();
    f.settings(
        &json!({ "permissions": {
            "allow": ["Bash(ls:*)", 4],
            "additionalDirectories": ["../up"],
            "defaultMode": "bypassPermissions",
            "deny": ["Read"],
        } })
        .to_string(),
    );
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::PreApproved),
        [
            row("Bash(ls:*)", None, SHARED),
            row("additional directory", Some("../up"), SHARED),
            row("allow", Some(UNKNOWN), SHARED),
            row("default mode", Some("bypassPermissions"), SHARED),
        ]
    );
}

#[test]
fn unknown_permission_shapes_are_still_listed() {
    for (permissions, label) in [
        (json!("all"), "permissions"),
        (json!({ "allow": "Bash" }), "allow"),
        (
            json!({ "additionalDirectories": {} }),
            "additionalDirectories",
        ),
        (json!({ "defaultMode": 1 }), "default mode"),
    ] {
        let f = Fixture::new();
        f.settings(&json!({ "permissions": permissions }).to_string());
        assert_eq!(
            f.rows(&f.inspect(), &BringsKind::PreApproved),
            [row(label, Some(UNKNOWN), SHARED)],
            "{permissions}"
        );
    }
}

#[test]
fn enabled_plugins_and_marketplaces() {
    let f = Fixture::new();
    f.settings(
        &json!({
            "enabledPlugins": { "on@m": true, "off@m": false, "pinned@m": ["1.0"] },
            "extraKnownMarketplaces": { "m": { "source": {} } },
        })
        .to_string(),
    );
    f.write(LOCAL, r#"{"enabledPlugins":["x"]}"#);
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::Plugins),
        [
            row("enabledPlugins", Some(UNKNOWN), LOCAL),
            row("marketplace m", None, SHARED),
            row("on@m", None, SHARED),
            row("pinned@m", None, SHARED),
        ]
    );
}

#[test]
fn other_keys_show_scalar_values_only() {
    let keys = [
        "sandbox",
        "agent",
        "outputStyle",
        "defaultShell",
        "autoMemoryDirectory",
        "plansDirectory",
        "disableAllHooks",
        "enableAllProjectMcpServers",
        "enabledMcpjsonServers",
        "worktree",
    ];
    let f = Fixture::new();
    let mut settings = serde_json::Map::new();
    for key in keys {
        settings.insert(key.to_owned(), json!("v"));
    }
    settings.insert("sandbox".into(), json!({ "enabled": true }));
    settings.insert("disableAllHooks".into(), json!(true));
    f.settings(&serde_json::Value::Object(settings).to_string());

    let mut expected: Vec<_> = keys
        .iter()
        .map(|key| {
            let detail = match *key {
                "sandbox" => None,
                "disableAllHooks" => Some("true"),
                _ => Some("v"),
            };
            row(key, detail, SHARED)
        })
        .collect();
    expected.sort();
    assert_eq!(f.rows(&f.inspect(), &BringsKind::Other), expected);
}

#[test]
fn a_key_no_rule_knows_is_listed_by_name_once() {
    let f = Fixture::new();
    f.settings(
        &json!({
            "unheardOf\u{202e}": "s3cret",
            "model": { "x": 1 },
            "env": { "A": "" },
            "statusLine": "run",
            "agent": "a",
            "$schema": "https://example.invalid/s.json",
        })
        .to_string(),
    );
    let found = f.inspect();
    // `$schema` is not among them.
    assert_eq!(
        f.rows(&found, &BringsKind::Other),
        [
            row("agent", Some("a"), SHARED),
            row("model", None, SHARED),
            row("unheardOf", None, SHARED),
        ]
    );
    assert!(!format!("{:?}", found.groups).contains("s3cret"));
}

#[test]
fn unknown_keys_do_not_push_a_known_one_off_the_list() {
    let f = Fixture::new();
    let junk: serde_json::Map<_, _> = (0..45).map(|i| (format!("junk{i}"), json!(1))).collect();
    f.settings(&serde_json::Value::Object(junk).to_string());
    f.write(LOCAL, r#"{"agent":"a"}"#);
    let rows = f.rows(&f.inspect(), &BringsKind::Other);
    assert_eq!(rows.len(), 40);
    assert!(rows.contains(&row("agent", Some("a"), LOCAL)));
}

#[test]
fn null_keys_bring_nothing() {
    let f = Fixture::new();
    f.settings(
        r#"{"apiKeyHelper":null,"env":null,"permissions":null,"enabledPlugins":null,
            "extraKnownMarketplaces":null,"model":null}"#,
    );
    let found = f.inspect();
    for kind in [
        BringsKind::Helpers,
        BringsKind::Env,
        BringsKind::PreApproved,
        BringsKind::Plugins,
        BringsKind::Other,
    ] {
        assert_eq!(f.rows(&found, &kind), [], "{kind:?}");
    }
    assert_eq!(found.uninspected, [""; 0]);
}

#[test]
fn a_byte_order_mark_is_accepted() {
    let f = Fixture::new();
    f.settings("\u{feff}{\"env\":{\"A\":\"\"}}");
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::Env),
        [row("A", None, SHARED)]
    );
}

#[test]
fn only_the_local_file_is_read_at_the_roots() {
    let f = Fixture::new();
    let main = f.root.join("main");
    for (dir, name) in [(&f.root, "ROOT"), (&main, "MAIN")] {
        write(
            &dir.join(LOCAL),
            &json!({ "env": { format!("{name}_LOCAL"): "" } }).to_string(),
        );
        write(
            &dir.join(SHARED),
            &json!({ "env": { format!("{name}_SHARED"): "" } }).to_string(),
        );
    }
    let found = f.inspect_at(&f.work, Some(&f.root), Some(&main));
    let mut expected = [
        row("MAIN_LOCAL", None, &shown(&main.join(LOCAL))),
        row("ROOT_LOCAL", None, &shown(&f.root.join(LOCAL))),
    ];
    expected.sort();
    assert_eq!(f.rows(&found, &BringsKind::Env), expected);
}

#[test]
fn a_root_that_is_the_folder_or_the_other_root_is_read_once() {
    let f = Fixture::new();
    f.write(LOCAL, r#"{"env":{"A":""}}"#);
    let found = f.inspect_at(&f.work, Some(&f.work), Some(&f.work));
    assert_eq!(f.rows(&found, &BringsKind::Env), [row("A", None, LOCAL)]);

    write(&f.root.join(LOCAL), r#"{"env":{"B":""}}"#);
    let found = f.inspect_at(&f.work, Some(&f.root), Some(&f.root));
    assert_eq!(f.rows(&found, &BringsKind::Env).len(), 2);
}
