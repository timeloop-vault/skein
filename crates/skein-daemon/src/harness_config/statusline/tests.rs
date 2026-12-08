use super::*;

fn cmd(command: &str) -> String {
    format!(r#"{{"statusLine":{{"type":"command","command":"{command}"}}}}"#)
}

#[test]
fn the_first_layer_with_a_command_wins() {
    let got =
        resolve_user_statusline(&[Some(cmd("local")), Some(cmd("project")), Some(cmd("user"))]);
    assert_eq!(got.expect("a status line").command, "local");
}

#[test]
fn missing_bad_and_non_command_layers_are_skipped() {
    let layers = [
        None,
        Some("{not json".to_owned()),
        Some(r#"{"statusLine":{"type":"static","command":"x"}}"#.to_owned()),
        Some(r#"{"statusLine":{"type":"command","command":"   "}}"#.to_owned()),
        Some(r#"{"statusLine":{"type":"command"}}"#.to_owned()),
        Some(r#"{"other":1}"#.to_owned()),
        Some(cmd("user")),
    ];
    assert_eq!(
        resolve_user_statusline(&layers).expect("user").command,
        "user"
    );
    assert_eq!(resolve_user_statusline::<String>(&[None, None]), None);
    assert_eq!(resolve_user_statusline::<String>(&[]), None);
}

#[test]
fn padding_and_refresh_interval_are_kept() {
    let text = r#"{"statusLine":{"type":"command","command":"c","padding":2,"refreshInterval":5}}"#;
    let got = resolve_user_statusline(&[Some(text)]).expect("a status line");
    assert_eq!(got.padding, Some(json!(2)));
    assert_eq!(got.refresh_interval, Some(json!(5)));
}

#[test]
fn files_are_read_in_precedence_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cwd = dir.path().join("work");
    let cfg = dir.path().join("cfg");
    std::fs::create_dir_all(cwd.join(".claude")).expect("mkdir");
    std::fs::create_dir_all(&cfg).expect("mkdir");
    std::fs::write(cfg.join("settings.json"), cmd("user")).expect("write");
    let got = read_user_statusline(&cwd, Some(cfg.clone()), None);
    assert_eq!(got.expect("user").command, "user");
    std::fs::write(cwd.join(".claude/settings.json"), cmd("project")).expect("write");
    let got = read_user_statusline(&cwd, Some(cfg.clone()), None);
    assert_eq!(got.expect("project").command, "project");
    std::fs::write(cwd.join(".claude/settings.local.json"), cmd("local")).expect("write");
    let got = read_user_statusline(&cwd, Some(cfg), None);
    assert_eq!(got.expect("local").command, "local");
}

#[test]
fn the_user_dir_falls_back_to_home_dot_claude() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("home/.claude")).expect("mkdir");
    std::fs::write(dir.path().join("home/.claude/settings.json"), cmd("home")).expect("write");
    let got = read_user_statusline(
        &dir.path().join("nowhere"),
        None,
        Some(dir.path().join("home")),
    );
    assert_eq!(got.expect("home").command, "home");
    assert_eq!(read_user_statusline(dir.path(), None, None), None);
}

fn plan(script: &str, user: Option<UserStatusLine>) -> StatuslinePlan {
    StatuslinePlan {
        script: PathBuf::from(script),
        user,
    }
}

fn parse(json: Option<String>) -> Value {
    serde_json::from_str(&json.expect("settings json")).expect("valid json")
}

#[test]
fn neither_wheel_nor_status_line_is_no_settings() {
    assert_eq!(settings_json(false, None), None);
}

#[test]
fn the_wheel_alone_is_the_old_object() {
    assert_eq!(
        settings_json(true, None).as_deref(),
        Some(r#"{"wheelScrollAccelerationEnabled":false}"#)
    );
}

#[test]
fn the_status_line_alone() {
    let v = parse(settings_json(
        false,
        Some(&plan("/r/statusline/skein-statusline.sh", None)),
    ));
    assert_eq!(
        v,
        json!({"statusLine": {"type": "command", "command": "sh \"/r/statusline/skein-statusline.sh\""}})
    );
}

#[test]
fn both_in_one_object_with_the_users_padding_and_refresh() {
    let user = UserStatusLine {
        command: "mine".to_owned(),
        padding: Some(json!(1)),
        refresh_interval: Some(json!(30)),
    };
    let v = parse(settings_json(true, Some(&plan("/r/s.sh", Some(user)))));
    assert_eq!(
        v,
        json!({
            "wheelScrollAccelerationEnabled": false,
            "statusLine": {"type": "command", "command": "sh \"/r/s.sh\"", "padding": 1, "refreshInterval": 30}
        })
    );
}

#[test]
fn a_path_with_spaces_and_backslashes_is_quoted_and_converted() {
    let v = parse(settings_json(
        false,
        Some(&plan(
            r"C:\Program Files\Skein\res\statusline\skein-statusline.sh",
            None,
        )),
    ));
    assert_eq!(
        v["statusLine"]["command"],
        r#"sh "C:/Program Files/Skein/res/statusline/skein-statusline.sh""#
    );
}

#[test]
fn the_user_command_is_the_env_value() {
    let user = UserStatusLine {
        command: "mine".to_owned(),
        padding: None,
        refresh_interval: None,
    };
    assert_eq!(plan("/s.sh", Some(user)).user_command(), Some("mine"));
    assert_eq!(plan("/s.sh", None).user_command(), None);
}

#[test]
fn the_shipped_wrapper_keeps_its_key_lines() {
    let script = include_str!(
        "../../../../../app/src-tauri/harness-config/claude-plugin/statusline/skein-statusline.sh"
    );
    for needle in [
        r#"printf '%s' "$input" | sh -c "$SKEIN_USER_STATUSLINE""#,
        r#"*'"rate_limits"'*"#,
        r#""${SKEIN_REVIEW_URL%/mcp}/api/harness/plan-usage""#,
        r#"-H "Authorization: Bearer $SKEIN_REVIEW_TOKEN""#,
        r#"-H "X-Skein-Harness: $SKEIN_HARNESS_ID""#,
        "curl -fsS -m 3 -o /dev/null",
        "-ge 10",
    ] {
        assert!(script.contains(needle), "wrapper lost: {needle}");
    }
    assert!(script.trim_end().ends_with("exit 0"));
    assert!(!script.contains('\r'), "the wrapper must stay LF");
}
