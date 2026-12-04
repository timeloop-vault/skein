use super::*;

#[test]
fn pty_event_json_is_pinned() {
    let data = PtyEvent::Data { chunk: "hi".into() };
    assert_eq!(
        serde_json::to_string(&data).unwrap(),
        r#"{"kind":"data","chunk":"hi"}"#
    );
    let exit = PtyEvent::Exit { code: Some(3) };
    assert_eq!(
        serde_json::to_string(&exit).unwrap(),
        r#"{"kind":"exit","code":3}"#
    );
    let none = PtyEvent::Exit { code: None };
    assert_eq!(
        serde_json::to_string(&none).unwrap(),
        r#"{"kind":"exit","code":null}"#
    );
    let grid = PtyEvent::Grid { rows: 24, cols: 80 };
    assert_eq!(
        serde_json::to_string(&grid).unwrap(),
        r#"{"kind":"grid","rows":24,"cols":80}"#
    );
    for e in [data, exit, none, grid] {
        let back: PtyEvent = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }
}

#[test]
fn opencode_event_round_trips() {
    let e = OpencodeEvent::SessionCreated {
        session_id: "s1".into(),
        parent_id: None,
    };
    let text = serde_json::to_string(&e).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"session_created","session_id":"s1","parent_id":null}"#
    );
    let back: OpencodeEvent = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
}

#[test]
fn claude_event_round_trips() {
    let e = ClaudeEvent::BackgroundEnd {
        task_id: "t".into(),
        task_kind: BackgroundKind::PowerShell,
        agent_id: None,
        status: OutcomeStatus::SubagentEnded,
        exit_code: Some(0),
    };
    let text = serde_json::to_string(&e).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"background_end","task_id":"t","task_kind":"powershell","agent_id":null,"status":"subagent_ended","exit_code":0}"#
    );
    let back: ClaudeEvent = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
}
