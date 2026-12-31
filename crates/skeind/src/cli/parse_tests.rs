use std::path::PathBuf;

use super::*;

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |name| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }
}

fn run(sub: &str, args: &[&str], env: &[(&str, &str)]) -> Result<Command, String> {
    parse(sub, args.iter().map(ToString::to_string), env_of(env))
}

fn inv(sub: &str, args: &[&str], env: &[(&str, &str)]) -> Invocation {
    match run(sub, args, env).unwrap() {
        Command::Cli(i) => i,
        other => panic!("not a cli invocation: {other:?}"),
    }
}

const ID: [&str; 4] = ["--identifier", "x.y", "--data-dir", "d"];

fn with_id(extra: &[&str]) -> Vec<String> {
    ID.iter().chain(extra).map(ToString::to_string).collect()
}

fn conn() -> Conn {
    Conn {
        identifier: "x.y".into(),
        data_dir: PathBuf::from("d"),
    }
}

#[test]
fn pair_with_no_options() {
    let i = inv("pair", &ID, &[]);
    assert_eq!(i.conn, conn());
    assert_eq!(
        i.action,
        Action::Pair {
            name: None,
            expires_in_secs: None
        }
    );
}

#[test]
fn pair_with_name_and_expiry_in_any_order() {
    let want = Action::Pair {
        name: Some("my phone".into()),
        expires_in_secs: Some(30 * 86400),
    };
    let a = with_id(&["--name", "my phone", "--expires", "30d"]);
    let b: Vec<String> = ["--expires", "30d", "--name", "my phone"]
        .iter()
        .map(ToString::to_string)
        .chain(a[..4].iter().cloned())
        .collect();
    for args in [a, b] {
        match parse("pair", args, env_of(&[])).unwrap() {
            Command::Cli(i) => assert_eq!(i.action, want),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn devices_lists_and_revokes() {
    assert_eq!(inv("devices", &ID, &[]).action, Action::List);
    let mut args = with_id(&["revoke", "dev-1"]);
    let i = match parse("devices", args.clone(), env_of(&[])).unwrap() {
        Command::Cli(i) => i,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        i.action,
        Action::Revoke {
            device_id: "dev-1".into()
        }
    );
    // The id may come before the flags too.
    args = ["revoke", "dev-1"]
        .iter()
        .map(ToString::to_string)
        .chain(args[..4].iter().cloned())
        .collect();
    assert!(matches!(
        parse("devices", args, env_of(&[])).unwrap(),
        Command::Cli(Invocation {
            action: Action::Revoke { .. },
            ..
        })
    ));
}

#[test]
fn help_wins() {
    assert_eq!(run("pair", &["--help"], &[]).unwrap(), Command::Help);
    assert_eq!(run("devices", &["-h"], &[]).unwrap(), Command::Help);
}

#[test]
fn env_is_the_fallback_for_both_settings() {
    let env = [(IDENTIFIER_ENV, "env.id"), (DATA_DIR_ENV, "envdir")];
    let i = inv("devices", &[], &env);
    assert_eq!(i.conn.identifier, "env.id");
    assert_eq!(i.conn.data_dir, PathBuf::from("envdir"));
}

#[test]
fn flag_beats_env() {
    let env = [(IDENTIFIER_ENV, "env.id"), (DATA_DIR_ENV, "envdir")];
    let i = inv("pair", &ID, &env);
    assert_eq!(i.conn, conn());
    // Mixed: one from the flag, one from the environment.
    let i = inv("pair", &["--identifier", "x.y"], &env);
    assert_eq!(i.conn.identifier, "x.y");
    assert_eq!(i.conn.data_dir, PathBuf::from("envdir"));
}

#[test]
fn empty_env_counts_as_unset() {
    let env = [(IDENTIFIER_ENV, ""), (DATA_DIR_ENV, "")];
    let e = run("pair", &[], &env).unwrap_err();
    assert!(
        e.contains("--identifier") && e.contains(IDENTIFIER_ENV),
        "{e}"
    );
    let e = run("pair", &["--identifier", "a"], &env).unwrap_err();
    assert!(e.contains("--data-dir") && e.contains(DATA_DIR_ENV), "{e}");
}

#[test]
fn missing_settings_name_the_flag_and_the_variable() {
    let e = run("devices", &["--data-dir", "d"], &[]).unwrap_err();
    assert!(
        e.contains("--identifier") && e.contains("SKEIND_IDENTIFIER"),
        "{e}"
    );
    let e = run("devices", &["--identifier", "a"], &[]).unwrap_err();
    assert!(
        e.contains("--data-dir") && e.contains("SKEIND_DATA_DIR"),
        "{e}"
    );
}

#[test]
fn revoke_needs_exactly_one_id() {
    let e = parse("devices", with_id(&["revoke"]), env_of(&[])).unwrap_err();
    assert!(e.contains("device id"), "{e}");
    let e = parse("devices", with_id(&["revoke", "a", "b"]), env_of(&[])).unwrap_err();
    assert!(e.contains("unexpected argument `b`"), "{e}");
}

#[test]
fn stray_and_unknown_arguments_are_refused() {
    let e = parse("devices", with_id(&["frobnicate"]), env_of(&[])).unwrap_err();
    assert!(e.contains("unknown argument `frobnicate`"), "{e}");
    let e = parse("pair", with_id(&["extra"]), env_of(&[])).unwrap_err();
    assert!(e.contains("unexpected argument `extra`"), "{e}");
    let e = parse("pair", with_id(&["--nope"]), env_of(&[])).unwrap_err();
    assert!(e.contains("unknown argument `--nope`"), "{e}");
    // The pair-only flags do not exist for devices.
    let e = parse("devices", with_id(&["--name", "x"]), env_of(&[])).unwrap_err();
    assert!(e.contains("unknown argument `--name`"), "{e}");
    // The run-mode flags are not host options.
    let e = parse("pair", with_id(&["--log-dir", "l"]), env_of(&[])).unwrap_err();
    assert!(e.contains("--log-dir"), "{e}");
}

#[test]
fn repeated_and_valueless_flags_are_refused() {
    for flag in ["--identifier", "--data-dir", "--name", "--expires"] {
        let e = parse("pair", with_id(&[flag, "5m", flag, "5m"]), env_of(&[]));
        assert!(e.is_err(), "{flag} twice was accepted");
    }
    let e = parse(
        "pair",
        with_id(&["--name", "a", "--name", "b"]),
        env_of(&[]),
    )
    .unwrap_err();
    assert!(e.contains("`--name` given twice"), "{e}");
    let e = parse("pair", with_id(&["--name"]), env_of(&[])).unwrap_err();
    assert!(e.contains("`--name` needs a value"), "{e}");
    let e = parse("pair", with_id(&["--name", ""]), env_of(&[])).unwrap_err();
    assert!(e.contains("needs a value"), "{e}");
}

#[test]
fn bad_expiry_fails_the_parse() {
    let e = parse("pair", with_id(&["--expires", "30"]), env_of(&[])).unwrap_err();
    assert!(e.contains("--expires"), "{e}");
}

#[test]
fn parse_expiry_table() {
    let ok = [
        ("1s", 1),
        ("90s", 90),
        ("5m", 300),
        ("12h", 43_200),
        ("30d", 2_592_000),
        ("007s", 7),
        ("18446744073709551615s", u64::MAX),
    ];
    for (text, want) in ok {
        assert_eq!(parse_expiry(text), Ok(want), "{text}");
    }
    let bad = [
        "", "0s", "0d", "-5m", "+5m", "30", "5", "d", "s", "5w", "5y", "5M", "5D", "1.5h", "1 h",
        " 5m", "5m ", "abc", "5mm", "m5", "5é",
    ];
    for text in bad {
        assert!(parse_expiry(text).is_err(), "accepted {text:?}");
    }
}

#[test]
fn parse_expiry_overflow_is_too_large() {
    let e = parse_expiry("18446744073709551615d").unwrap_err();
    assert!(e.contains("too large"), "{e}");
    let e = parse_expiry("99999999999999999999999s").unwrap_err();
    assert!(e.contains("--expires"), "{e}");
}

#[test]
fn only_the_host_commands_are_subcommands() {
    assert!(is_subcommand("pair"));
    assert!(is_subcommand("devices"));
    assert!(is_subcommand("update"));
    assert!(is_subcommand("peers"));
    for other in [
        "",
        "Pair",
        "device",
        "peer",
        "rooms",
        "revoke",
        "--pair",
        "--identifier",
    ] {
        assert!(!is_subcommand(other), "{other}");
    }
}

#[test]
fn peers_lists_sets_rooms_and_revokes() {
    assert_eq!(inv("peers", &ID, &[]).action, Action::Peers);
    assert_eq!(inv("peers", &ID, &[]).conn, conn());
    for (word, allowed) in [("on", true), ("off", false)] {
        let mut args = vec!["rooms", "d-1", word];
        args.extend(ID);
        assert_eq!(
            inv("peers", &args, &[]).action,
            Action::PeersRooms {
                daemon_id: "d-1".into(),
                allowed
            }
        );
    }
    let mut args = vec!["revoke", "d-1"];
    args.extend(ID);
    assert_eq!(
        inv("peers", &args, &[]).action,
        Action::PeersRevoke {
            daemon_id: "d-1".into()
        }
    );
    assert_eq!(run("peers", &["--help"], &[]).unwrap(), Command::Help);
}

#[test]
fn peers_refuses_bad_arguments() {
    let cases: [(&[&str], &str); 9] = [
        (&["rooms"], "`rooms` needs a daemon id"),
        (&["rooms", "a"], "`rooms` needs `on` or `off`"),
        (&["rooms", "a", "On"], "not `On`"),
        (&["rooms", "a", "yes"], "not `yes`"),
        (&["rooms", "a", "on", "b"], "unexpected argument `b`"),
        (&["revoke"], "`revoke` needs a daemon id"),
        (&["revoke", "a", "b"], "unexpected argument `b`"),
        (&["list"], "unknown argument `list`"),
        (&["--name", "x"], "unknown argument `--name`"),
    ];
    for (args, want) in cases {
        let e = parse("peers", with_id(args), env_of(&[])).unwrap_err();
        assert!(e.contains(want), "{args:?}: {e}");
    }
}

#[test]
fn update_with_and_without_a_version() {
    assert_eq!(
        inv("update", &ID, &[]).action,
        Action::Update { version: None }
    );
    let mut args = vec!["--version", "v1.2.3"];
    args.extend(ID);
    let i = inv("update", &args, &[]);
    assert_eq!(i.conn, conn());
    assert_eq!(
        i.action,
        Action::Update {
            version: Some("v1.2.3".to_owned())
        }
    );
}

#[test]
fn update_takes_the_host_variables_and_no_positionals() {
    let env = [("SKEIND_IDENTIFIER", "x.y"), ("SKEIND_DATA_DIR", "d")];
    assert_eq!(inv("update", &[], &env).conn, conn());
    assert!(run("update", &["extra"], &env).is_err());
    assert!(run("update", &["--version"], &env).is_err());
    assert!(run("update", &["--version", "1", "--version", "2"], &env).is_err());
    assert!(run("update", &["--name", "x"], &env).is_err());
    assert!(run("pair", &["--version", "1"], &env).is_err());
    assert!(run("devices", &["--version", "1"], &env).is_err());
}

fn accept(args: &[&str]) -> Result<Action, String> {
    let all: Vec<&str> = ID.iter().chain(args).copied().collect();
    run("accept", &all, &[]).map(|c| match c {
        Command::Cli(i) => i.action,
        other => panic!("not a cli invocation: {other:?}"),
    })
}

fn on(address: Option<&str>, port: Option<u16>, root: Option<&str>) -> Action {
    Action::Accept(AcceptAction::On {
        address: address.map(str::to_owned),
        port,
        workspace_root: root.map(str::to_owned),
    })
}

#[test]
fn accept_status_off_and_bare() {
    for args in [&[][..], &["status"]] {
        assert_eq!(accept(args).unwrap(), Action::Accept(AcceptAction::Status));
    }
    assert_eq!(accept(&["off"]).unwrap(), Action::Accept(AcceptAction::Off));
}

#[test]
fn accept_on_takes_its_flags() {
    assert_eq!(accept(&["on"]).unwrap(), on(None, None, None));
    assert_eq!(
        accept(&["--port", "8000", "on", "--address", "::1"]).unwrap(),
        on(Some("::1"), Some(8000), None)
    );
    assert_eq!(
        accept(&["on", "--no-workspace-root"]).unwrap(),
        on(None, None, Some(""))
    );
}

#[test]
fn a_relative_workspace_root_is_made_absolute() {
    let want = std::env::current_dir().unwrap().join("ws");
    assert_eq!(
        accept(&["on", "--workspace-root", "ws"]).unwrap(),
        on(None, None, want.to_str())
    );
}

#[test]
fn accept_bad_input_is_an_error() {
    let cases: [(&[&str], &str); 12] = [
        (&["maybe"], "unknown argument"),
        (&["on", "now"], "unexpected argument"),
        (&["on", "--nope"], "unknown argument"),
        (&["on", "--address"], "needs a value"),
        (&["on", "--port", "x"], "port number"),
        (&["on", "--port", "65536"], "port number"),
        (&["on", "--port", "1", "--port", "2"], "given twice"),
        (
            &["on", "--no-workspace-root", "--no-workspace-root"],
            "given twice",
        ),
        (
            &["on", "--workspace-root", "a", "--no-workspace-root"],
            "exclude",
        ),
        (&["off", "--port", "1"], "only for `accept on`"),
        (&["status", "--no-workspace-root"], "only for `accept on`"),
        (&["--address", "::1"], "only for `accept on`"),
    ];
    for (args, want) in cases {
        let e = accept(args).unwrap_err();
        assert!(e.contains(want), "{args:?}: {e}");
    }
    assert!(run("devices", &["--port", "1"], &[]).is_err());
}
