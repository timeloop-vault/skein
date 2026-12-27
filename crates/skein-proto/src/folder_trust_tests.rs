//! Golden wire test of the folder-trust report (#1120).

use serde_json::json;

use super::*;

#[test]
fn the_report_pins_its_wire_form() {
    let report = FolderTrustReport {
        state: FolderTrustState::Untrusted,
        trusted_by: None,
        folder: "C:/work/repo".into(),
        covers_worktrees: true,
        reason: None,
        brings: vec![BringsGroup {
            kind: BringsKind::McpServers,
            total: 2,
            items: vec![BringsItem {
                label: "db".into(),
                detail: Some("node db.js".into()),
                source: ".mcp.json".into(),
            }],
        }],
        uninspected: vec!["x: too large".into()],
        token: "ab12".into(),
    };
    let wire = json!({
        "state": "untrusted",
        "folder": "C:/work/repo",
        "coversWorktrees": true,
        "brings": [{
            "kind": "mcpServers",
            "total": 2,
            "items": [{"label": "db", "detail": "node db.js", "source": ".mcp.json"}],
        }],
        "uninspected": ["x: too large"],
        "token": "ab12",
    });
    pins(&report, wire);
}

#[test]
fn a_trusted_report_says_who_and_has_no_reason() {
    let report = FolderTrustReport {
        state: FolderTrustState::Trusted,
        trusted_by: Some("skein".into()),
        folder: "C:/work/repo".into(),
        covers_worktrees: false,
        reason: None,
        brings: vec![],
        uninspected: vec![],
        token: String::new(),
    };
    let wire = json!({
        "state": "trusted",
        "trustedBy": "skein",
        "folder": "C:/work/repo",
        "coversWorktrees": false,
        "brings": [],
        "uninspected": [],
        "token": "",
    });
    pins(&report, wire);
}

#[test]
fn an_unreadable_report_carries_its_reason_and_a_pre_approved_group() {
    let report = FolderTrustReport {
        state: FolderTrustState::Unreadable,
        trusted_by: None,
        folder: "C:/work/repo".into(),
        covers_worktrees: false,
        reason: Some(".claude.json: not valid JSON".into()),
        brings: vec![BringsGroup {
            kind: BringsKind::PreApproved,
            total: 1,
            items: vec![BringsItem {
                label: "Bash(ls:*)".into(),
                detail: None,
                source: ".claude/settings.json".into(),
            }],
        }],
        uninspected: vec![],
        token: "ab12".into(),
    };
    let wire = json!({
        "state": "unreadable",
        "folder": "C:/work/repo",
        "coversWorktrees": false,
        "reason": ".claude.json: not valid JSON",
        "brings": [{
            "kind": "preApproved",
            "total": 1,
            "items": [{"label": "Bash(ls:*)", "source": ".claude/settings.json"}],
        }],
        "uninspected": [],
        "token": "ab12",
    });
    pins(&report, wire);
}

/// `report` and `wire` are each other's form.
fn pins(report: &FolderTrustReport, wire: serde_json::Value) {
    assert_eq!(serde_json::to_value(report).unwrap(), wire);
    assert_eq!(
        &serde_json::from_value::<FolderTrustReport>(wire).unwrap(),
        report
    );
}

#[test]
fn the_trusted_folders_reply_pins_its_wire_form() {
    let reply = TrustedFolders {
        folders: vec![TrustedFolder {
            key: "k".into(),
            folder: "/w/p".into(),
            trusted_at_ms: 7,
            origin: "remote".into(),
        }],
        hidden: 2,
    };
    let wire = json!({"folders": [
        {"key": "k", "folder": "/w/p", "trustedAtMs": 7, "origin": "remote"}
    ], "hidden": 2});
    assert_eq!(serde_json::to_value(&reply).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<TrustedFolders>(wire).unwrap(),
        reply
    );
}
