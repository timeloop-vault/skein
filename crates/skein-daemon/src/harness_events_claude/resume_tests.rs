//! #336: a transcript that ends mid-turn, replayed on attach. A fresh
//! process (right after `pty_spawn`) cannot be mid-turn, so the replay
//! must read `AwaitingPrompt`; any other attach keeps the transcript's
//! own verdict, since a live process may be mid long tool call.

use super::tests::{drain_brief, drain_until, test_manager};
use super::*;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use tempfile::TempDir;

const USER_PROMPT: &str = r#"{"type":"user","sessionId":"x","message":{"role":"user","content":[{"type":"text","text":"list files"}]}}"#;
const TOOL_USE: &str = r#"{"type":"assistant","sessionId":"x","message":{"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}]}}"#;
const TOOL_RESULT: &str = r#"{"type":"user","sessionId":"x","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"a.txt"}]}}"#;
const END_TURN: &str = r#"{"type":"assistant","sessionId":"x","message":{"role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"done"}]}}"#;

fn write_rows(path: &Path, rows: &[&str]) {
    let mut f = fs::File::create(path).unwrap();
    for row in rows {
        writeln!(f, "{row}").unwrap();
    }
    f.sync_all().unwrap();
}

fn append_row(path: &Path, row: &str) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(f, "{row}").unwrap();
    f.sync_all().unwrap();
}

/// Attach to a transcript holding `rows`, returning what the attach emitted.
fn attach(
    rows: &[&str],
    fresh_process: bool,
) -> (
    TempDir,
    std::path::PathBuf,
    ClaudeEventsManager,
    mpsc::Receiver<ClaudeEvent>,
) {
    attach_with(
        rows,
        ProcessFreshness {
            fresh_process,
            spawned_at_ms: None,
        },
    )
}

fn attach_with(
    rows: &[&str],
    freshness: ProcessFreshness,
) -> (
    TempDir,
    std::path::PathBuf,
    ClaudeEventsManager,
    mpsc::Receiver<ClaudeEvent>,
) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("session.jsonl");
    if !rows.is_empty() {
        write_rows(&path, rows);
    }
    let (tx, rx) = mpsc::channel();
    let manager = test_manager();
    manager
        .attach_at_with(
            "harness-1",
            path.clone(),
            move |event| {
                let _ = tx.send(event);
            },
            None,
            freshness,
        )
        .unwrap();
    (dir, path, manager, rx)
}

fn has(events: &[ClaudeEvent], f: impl Fn(&ClaudeEvent) -> bool) -> bool {
    events.iter().any(f)
}

/// #854: rows stamped before and after a spawn at 12:00:10.
const SPAWN: &str = "2026-01-01T12:00:10.000Z";
const OLD_TOOL_USE: &str = r#"{"type":"assistant","timestamp":"2026-01-01T12:00:00.000Z","sessionId":"x","message":{"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}]}}"#;
const NEW_USER_PROMPT: &str = r#"{"type":"user","timestamp":"2026-01-01T12:00:20.000Z","sessionId":"x","message":{"role":"user","content":[{"type":"text","text":"list files"}]}}"#;
const NEW_TOOL_USE: &str = r#"{"type":"assistant","timestamp":"2026-01-01T12:00:30.000Z","sessionId":"x","message":{"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}]}}"#;

fn spawned(fresh_process: bool, at: Option<&str>) -> ProcessFreshness {
    ProcessFreshness {
        fresh_process,
        spawned_at_ms: at
            .map(|s| u64::try_from(skein_harness::time::parse_iso8601_ms(s).unwrap()).unwrap()),
    }
}

fn is_awaiting(evs: &[ClaudeEvent]) -> bool {
    has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
}

#[test]
fn tail_older_than_the_spawn_settles_even_when_the_flag_says_not_fresh() {
    let (_d, _p, _m, rx) = attach_with(&[USER_PROMPT, OLD_TOOL_USE], spawned(false, Some(SPAWN)));
    let events = drain_until(&rx, is_awaiting);
    assert!(is_awaiting(&events));
    assert!(!has(&events, |e| matches!(e, ClaudeEvent::AssistantTurn)));
}

#[test]
fn tail_newer_than_the_spawn_keeps_its_verdict_even_when_the_flag_says_fresh() {
    let (_d, _p, _m, rx) =
        attach_with(&[NEW_USER_PROMPT, NEW_TOOL_USE], spawned(true, Some(SPAWN)));
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AssistantTurn))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AssistantTurn)));
    assert!(!is_awaiting(&events));
}

#[test]
fn unknown_spawn_time_falls_back_to_the_flag() {
    let (_d, _p, _m, rx) = attach_with(&[NEW_USER_PROMPT, NEW_TOOL_USE], spawned(true, None));
    let events = drain_until(&rx, is_awaiting);
    assert!(is_awaiting(&events));

    let (_d, _p, _m, rx) = attach_with(&[NEW_USER_PROMPT, NEW_TOOL_USE], spawned(false, None));
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AssistantTurn))
    });
    assert!(!is_awaiting(&events));
}

/// A trailing row the initial-event scan ignores (a hook `system` row, an
/// `attachment`, a `custom-title` row) must not date the tail: the stale
/// pre-spawn `tool_use` still settles even though that row is newer than
/// the spawn.
#[test]
fn a_trailing_non_turn_row_after_the_spawn_does_not_date_the_tail() {
    const HOOK: &str = r#"{"type":"system","subtype":"hook","timestamp":"2026-01-01T12:00:20.000Z","sessionId":"x"}"#;
    const ATTACHMENT: &str =
        r#"{"type":"attachment","timestamp":"2026-01-01T12:00:21.000Z","sessionId":"x"}"#;
    const TITLE: &str = r#"{"type":"custom-title","customTitle":"t","sessionId":"x"}"#;
    let (_d, _p, _m, rx) = attach_with(
        &[USER_PROMPT, OLD_TOOL_USE, HOOK, ATTACHMENT, TITLE],
        spawned(false, Some(SPAWN)),
    );
    let events = drain_until(&rx, is_awaiting);
    assert!(is_awaiting(&events));
    assert!(!has(&events, |e| matches!(e, ClaudeEvent::AssistantTurn)));
}

#[test]
fn tail_without_a_timestamp_falls_back_to_the_flag() {
    let (_d, _p, _m, rx) = attach_with(&[USER_PROMPT, TOOL_USE], spawned(true, Some(SPAWN)));
    let events = drain_until(&rx, is_awaiting);
    assert!(is_awaiting(&events));

    let (_d, _p, _m, rx) = attach_with(&[USER_PROMPT, TOOL_USE], spawned(false, Some(SPAWN)));
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AssistantTurn))
    });
    assert!(!is_awaiting(&events));
}

#[test]
fn fresh_attach_on_tool_use_tail_is_awaiting_prompt() {
    let (_d, _p, _m, rx) = attach(&[USER_PROMPT, TOOL_USE], true);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));
    assert!(!has(&events, |e| matches!(e, ClaudeEvent::AssistantTurn)));
}

#[test]
fn fresh_attach_on_tool_result_tail_is_awaiting_prompt() {
    let (_d, _p, _m, rx) = attach(&[USER_PROMPT, TOOL_USE, TOOL_RESULT], true);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));
    assert!(!has(&events, |e| matches!(
        e,
        ClaudeEvent::ToolUseResult | ClaudeEvent::AssistantTurn
    )));
}

#[test]
fn fresh_attach_on_user_prompt_tail_is_awaiting_prompt() {
    let (_d, _p, _m, rx) = attach(&[USER_PROMPT], true);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));
    assert!(!has(&events, |e| matches!(
        e,
        ClaudeEvent::UserPrompt { .. }
    )));
}

/// The hard constraint: an attach to a process that is not fresh keeps
/// the transcript's verdict, so a live long tool call stays running.
#[test]
fn non_fresh_attach_on_tool_use_tail_stays_assistant_turn() {
    let (_d, _p, _m, rx) = attach(&[USER_PROMPT, TOOL_USE], false);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AssistantTurn))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AssistantTurn)));
    assert!(!has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));
}

#[test]
fn live_rows_after_a_fresh_attach_are_not_rewritten() {
    let (_d, path, _m, rx) = attach(&[USER_PROMPT, TOOL_USE], true);
    let first = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });
    assert!(has(&first, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));

    append_row(&path, TOOL_USE);
    let live = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AssistantTurn))
    });
    assert!(
        has(&live, |e| matches!(e, ClaudeEvent::AssistantTurn)),
        "a live tool_use row must still read as a turn, got {live:?}"
    );
}

/// A manual reattach of a fresh-attached adapter re-runs the history scan
/// but must not apply the fresh-process rule: the process has been alive.
#[test]
fn reattach_of_a_fresh_attached_adapter_keeps_the_transcript_verdict() {
    let (_d, path, mgr, rx) = attach(&[USER_PROMPT, TOOL_USE], true);
    drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });

    mgr.simulate_dead_watch_for_test("harness-1");
    append_row(&path, TOOL_RESULT);

    let outcome = mgr.reattach("harness-1").unwrap();
    assert_eq!(outcome, ReattachOutcome::Reattached);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| {
            matches!(
                e,
                ClaudeEvent::UserPrompt { .. }
                    | ClaudeEvent::ToolUseResult
                    | ClaudeEvent::AssistantTurn
            )
        })
    });
    assert!(
        !has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)),
        "reattach must not apply the #336 rule, got {events:?}"
    );
    assert!(
        has(&events, |e| matches!(
            e,
            ClaudeEvent::UserPrompt { .. }
                | ClaudeEvent::ToolUseResult
                | ClaudeEvent::AssistantTurn
        )),
        "reattach replays the transcript's own non-terminal verdict, got {events:?}"
    );
}

#[test]
fn fresh_attach_on_clean_end_turn_tail_is_awaiting_prompt() {
    let (_d, _p, _m, rx) = attach(&[USER_PROMPT, END_TURN], true);
    let events = drain_until(&rx, |evs| {
        has(evs, |e| matches!(e, ClaudeEvent::AwaitingPrompt))
    });
    assert!(has(&events, |e| matches!(e, ClaudeEvent::AwaitingPrompt)));
}

#[test]
fn fresh_attach_on_a_missing_transcript_emits_no_initial_event() {
    let (_d, _p, _m, rx) = attach(&[], true);
    let events = drain_brief(&rx);
    assert!(events.is_empty(), "got {events:?}");
}
