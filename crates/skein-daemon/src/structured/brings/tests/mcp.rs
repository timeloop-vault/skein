//! `.mcp.json`, and that no secret of any file reaches the report.

use serde_json::json;
use skein_proto::folder_trust::BringsKind;

use super::{Fixture, row, shown, write};

#[test]
fn servers_of_the_folder_and_an_ancestor_name_their_file() {
    let f = Fixture::new();
    f.write(
        ".mcp.json",
        &json!({ "mcpServers": {
            "stdio": { "command": "serve", "args": ["--port", 1] },
            "web": { "type": "http", "url": "https://example.invalid/mcp" },
            "bare": {},
        } })
        .to_string(),
    );
    let above = f.root.join(".mcp.json");
    write(&above, r#"{"mcpServers":{"stdio":{"command":"other"}}}"#);
    let above = shown(&above);

    let mut expected = [
        row("bare", None, ".mcp.json"),
        row("stdio", Some("other"), &above),
        row("stdio", Some("serve --port 1"), ".mcp.json"),
        row("web", Some("https://example.invalid/mcp"), ".mcp.json"),
    ];
    expected.sort();
    assert_eq!(f.rows(&f.inspect(), &BringsKind::McpServers), expected);
}

#[test]
fn a_headers_helper_is_a_helper() {
    let f = Fixture::new();
    f.write(
        ".mcp.json",
        &json!({ "mcpServers": {
            "a": { "url": "u", "headersHelper": "make headers" },
            "b": { "url": "u", "headersHelper": ["x"] },
            "c": { "url": "u", "headersHelper": null },
        } })
        .to_string(),
    );
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::Helpers),
        [
            row("headersHelper (a)", Some("make headers"), ".mcp.json"),
            row("headersHelper (b)", Some("unrecognised shape"), ".mcp.json"),
        ]
    );
}

#[test]
fn an_unknown_server_list_is_listed_and_a_missing_one_is_not() {
    let f = Fixture::new();
    f.write(".mcp.json", r#"{"mcpServers":["a"]}"#);
    assert_eq!(
        f.rows(&f.inspect(), &BringsKind::McpServers),
        [row("mcpServers", Some("unrecognised shape"), ".mcp.json")]
    );
    f.write(".mcp.json", r#"{"other":1}"#);
    assert_eq!(f.rows(&f.inspect(), &BringsKind::McpServers), []);
}

#[test]
fn no_env_or_header_value_reaches_the_report() {
    let secrets = [
        "SECRET-env-settings",
        "SECRET-env-local",
        "SECRET-env-string",
        "SECRET-mcp-env",
        "SECRET-mcp-header",
        "SECRET-hook-env",
        "SECRET-helper-env",
        "SECRET-invalid",
    ];
    let f = Fixture::new();
    f.settings(
        &json!({
            "env": { "A": secrets[0], "B": { "nested": secrets[0] } },
            "statusLine": { "command": "line", "env": { "K": secrets[6] } },
            "hooks": { "Stop": [{ "hooks": [
                { "command": "run", "env": { "K": secrets[5] } },
            ] }] },
        })
        .to_string(),
    );
    f.write(
        ".claude/settings.local.json",
        &json!({ "env": secrets[2], "other": secrets[1] }).to_string(),
    );
    f.write(
        ".mcp.json",
        &json!({ "mcpServers": {
            "s": { "command": "c", "env": { "K": secrets[3] } },
            "h": { "url": "u", "headers": { "Authorization": secrets[4] } },
        } })
        .to_string(),
    );
    write(
        &f.root.join(".mcp.json"),
        &format!("{{\"env\": {}", secrets[7]),
    );

    let found = f.inspect();
    assert_ne!(found.uninspected, [""; 0]);
    let report = serde_json::to_string(&(&found.groups, &found.uninspected)).unwrap();
    for secret in secrets {
        assert!(!report.contains(secret), "{secret}: {report}");
    }
    assert!(report.contains("\"A\""));
}
