//! Session wrapper tests against a fake agent.

use std::thread;

use serde_json::json;

use super::support::Fake;
use super::{
    AcpError, ExistingSession, NewSession, initialize, load_session, new_session, resume_session,
    set_config_option, set_mode,
};

#[test]
fn set_config_option_sends_its_method_and_returns_the_reply() {
    let mut fake = Fake::new();
    let conn = fake.conn.clone();
    let t = thread::spawn(move || set_config_option(&conn, "sess-1", "model", "opus"));
    let req = fake.read();
    assert_eq!(req["method"], "session/set_config_option");
    assert_eq!(
        req["params"],
        json!({"sessionId": "sess-1", "configId": "model", "value": "opus"})
    );
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {"configOptions": []}}));
    assert_eq!(t.join().unwrap().unwrap(), json!({"configOptions": []}));
}

#[test]
fn initialize_then_new_session_sends_the_exact_json() {
    let mut fake = Fake::new();
    let conn = fake.conn.clone();
    let t = thread::spawn(move || {
        let init = initialize(&conn, "skein", "0.2.0")?;
        let started = new_session(
            &conn,
            NewSession {
                cwd: "/work",
                mcp_servers: json!([{"name": "skein"}]),
                mode: Some("plan"),
                claude_options: Some(json!({"model": "opus"})),
            },
        )?;
        Ok::<_, AcpError>((init, started))
    });

    let req = fake.read();
    assert_eq!(
        req,
        json!({"jsonrpc": "2.0", "id": req["id"], "method": "initialize", "params": {
            "protocolVersion": 1, "clientCapabilities": {"elicitation": {"form": {}}},
            "clientInfo": {"name": "skein", "version": "0.2.0"}}})
    );
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {
        "protocolVersion": 1, "agentCapabilities": {"loadSession": true},
        "agentInfo": {"name": "claude-agent-acp", "version": "0.117.0"}, "authMethods": []}}));

    let req = fake.read();
    assert_eq!(req["method"], "session/new");
    assert_eq!(
        req["params"],
        json!({
            "cwd": "/work",
            "mcpServers": [{"name": "skein"}],
            "configOptions": [{"configId": "mode", "value": "plan"}],
            "_meta": {"claudeCode": {"options": {"model": "opus"}}}
        })
    );
    fake.send(
        &json!({"jsonrpc": "2.0", "id": req["id"], "result": {"sessionId": "sess-1", "modes": {}}}),
    );

    let (init, started) = t.join().unwrap().unwrap();
    assert_eq!(init.agent_capabilities, json!({"loadSession": true}));
    assert_eq!(init.agent_info["version"], "0.117.0");
    assert_eq!(started.session_id, "sess-1");
    assert_eq!(started.raw["modes"], json!({}));
}

#[test]
fn new_session_without_options_omits_them() {
    let mut fake = Fake::new();
    let conn = fake.conn.clone();
    let t = thread::spawn(move || {
        new_session(
            &conn,
            NewSession {
                cwd: "/w",
                mcp_servers: json!([]),
                mode: None,
                claude_options: None,
            },
        )
    });
    let req = fake.read();
    assert_eq!(req["params"], json!({"cwd": "/w", "mcpServers": []}));
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {}}));
    // A reply without a session id is a protocol error.
    assert!(matches!(t.join().unwrap(), Err(AcpError::Protocol(_))));
}

#[test]
fn initialize_rejects_another_protocol_version() {
    let mut fake = Fake::new();
    let conn = fake.conn.clone();
    let t = thread::spawn(move || initialize(&conn, "skein", "0"));
    let req = fake.read();
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {"protocolVersion": 2}}));
    assert!(matches!(t.join().unwrap(), Err(AcpError::Protocol(m)) if m.contains("version")));
}

#[test]
fn resume_load_and_set_mode_send_their_methods() {
    let mut fake = Fake::new();
    let conn = fake.conn.clone();
    let t = thread::spawn(move || {
        let mk = || ExistingSession {
            session_id: "sess-1",
            cwd: "/w",
            mcp_servers: json!([]),
            claude_options: Some(json!({"a": 1})),
        };
        let r = resume_session(&conn, mk())?;
        let l = load_session(&conn, mk(), || {})?;
        set_mode(&conn, "sess-1", "acceptEdits")?;
        Ok::<_, AcpError>((r, l))
    });
    for method in ["session/resume", "session/load"] {
        let req = fake.read();
        assert_eq!(req["method"], method);
        assert_eq!(
            req["params"],
            json!({"sessionId": "sess-1", "cwd": "/w", "mcpServers": [],
                   "_meta": {"claudeCode": {"options": {"a": 1}}}})
        );
        fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {}}));
    }
    let req = fake.read();
    assert_eq!(req["method"], "session/set_mode");
    assert_eq!(
        req["params"],
        json!({"sessionId": "sess-1", "modeId": "acceptEdits"})
    );
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {}}));
    let (r, l) = t.join().unwrap().unwrap();
    assert_eq!(
        (r.session_id.as_str(), l.session_id.as_str()),
        ("sess-1", "sess-1")
    );
}
