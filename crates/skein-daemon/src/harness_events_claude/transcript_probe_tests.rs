//! Diagnostic probe (#937), not a regression test: replays a real session
//! transcript through the live tail and the parsers, and prints a report.
//!
//! Run with `SKEIN_TRANSCRIPT_PROBE=<abs path of <sid>.jsonl>`; optional
//! `SKEIN_TRANSCRIPT_PROBE_CHUNK` (merged rows per live step, default 1) and
//! `SKEIN_TRANSCRIPT_PROBE_MAX` (cap on merged rows replayed live).
//! Sidecars are read from the `<sid>/subagents/` folder beside the file.
//!
//! Method: part 1 is per line (`parse_value`, `ActionExtractor`, the harness
//! trackers) and gives line numbers; part 2 drives the real `tick` through
//! `attach_at` on a `TempDir` copy that grows step by step, rows of the main
//! file and sidecars merged by timestamp, so it behaves as a live tail.

#![allow(
    clippy::too_many_lines,
    clippy::print_stdout,
    clippy::items_after_statements
)]

use super::parse::parse_value;
use super::persist_tests::make_persisting_adapter_with_events;
use super::*;
use crate::harness_actions_claude::ActionExtractor;
use serde_json::Value;
use skein_harness::claude::background::BackgroundTasks;
use skein_harness::claude::local_command::LocalCommandTracker;
use skein_harness::claude::{
    Row, SubagentLifecycle, SubagentTransition, read_subagent_meta, row_from_value, subagents_dir,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};
use tempfile::TempDir;

macro_rules! p {
    ($out:expr, $($arg:tt)*) => {{ let _ = writeln!($out, $($arg)*); }};
}

fn bump(map: &mut BTreeMap<String, usize>, key: impl Into<String>) {
    *map.entry(key.into()).or_default() += 1;
}

fn short(s: &str) -> String {
    s.chars().take(40).collect()
}

fn describe(ev: &ClaudeEvent) -> String {
    match ev {
        ClaudeEvent::ToolUseStart { name } => format!("ToolUseStart({name})"),
        ClaudeEvent::UserPrompt { task_notification } => {
            format!("UserPrompt(task_notification={task_notification})")
        }
        ClaudeEvent::SubagentStart {
            agent_id,
            agent_type,
            description,
            initial,
        } => format!(
            "SubagentStart(id={} type={} desc={} initial={initial})",
            short(agent_id),
            agent_type.is_some(),
            description.is_some()
        ),
        ClaudeEvent::SubagentLabel { agent_id, .. } => {
            format!("SubagentLabel({})", short(agent_id))
        }
        ClaudeEvent::SubagentToolResult { agent_id } => {
            format!("SubagentToolResult({})", short(agent_id))
        }
        ClaudeEvent::SubagentEnd { agent_id, .. } => format!("SubagentEnd({})", short(agent_id)),
        ClaudeEvent::BackgroundStart {
            task_id,
            task_kind,
            initial,
            ..
        } => format!("BackgroundStart({task_id} {task_kind:?} initial={initial})"),
        ClaudeEvent::BackgroundEnd {
            task_id,
            task_kind,
            status,
            exit_code,
            ..
        } => format!("BackgroundEnd({task_id} {task_kind:?} {status:?} exit={exit_code:?})"),
        ClaudeEvent::CliVersion { version, .. } => format!("CliVersion({version})"),
        other => format!("{other:?}"),
    }
}

fn variant(ev: &ClaudeEvent) -> String {
    let d = format!("{ev:?}");
    d.split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("")
        .to_owned()
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn sidecars(main: &Path) -> Vec<PathBuf> {
    let Some(dir) = subagents_dir(main) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    v.sort();
    v
}

fn dump_hist(out: &mut String, title: &str, h: &BTreeMap<String, usize>) {
    p!(out, "{title}");
    for (k, v) in h {
        p!(out, "  {v:>5}  {k}");
    }
}

/// Part 1: everything that can be derived per line, with line numbers.
fn per_line_report(out: &mut String, main: &Path) {
    let lines = read_lines(main);
    let mut types: BTreeMap<String, usize> = BTreeMap::new();
    let mut other_types: BTreeMap<String, usize> = BTreeMap::new();
    let mut versions: BTreeMap<String, usize> = BTreeMap::new();
    let mut fields: BTreeMap<String, usize> = BTreeMap::new();
    let mut keys_by_type: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut bad_json = 0usize;
    let mut notif_carriers = 0usize;
    let mut timeline = Vec::new();
    let mut ev_hist: BTreeMap<String, usize> = BTreeMap::new();
    let mut action_hist: BTreeMap<String, usize> = BTreeMap::new();
    let mut action_lines = Vec::new();
    let mut produced: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut local_cmd_lines = Vec::new();
    let mut bg_lines = Vec::new();
    let mut in_turn = false;
    let mut parse_tracker = LocalCommandTracker::default();
    let mut probe_tracker = LocalCommandTracker::default();
    let mut extractor = ActionExtractor::new();
    let mut bg = BackgroundTasks::default();

    for (i, line) in lines.iter().enumerate() {
        let n = i + 1;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            bad_json += 1;
            continue;
        };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("<none>");
        let key = match v.get("subtype").and_then(Value::as_str) {
            Some(st) => format!("{ty}/{st}"),
            None => ty.to_owned(),
        };
        bump(&mut types, key);
        if matches!(row_from_value(&v), Some(Row::Other { .. })) {
            bump(&mut other_types, ty);
        }
        if let Some(ver) = v.get("version").and_then(Value::as_str) {
            bump(&mut versions, format!("version={ver}"));
        }
        for f in [
            "entrypoint",
            "userType",
            "isSidechain",
            "isMeta",
            "permissionMode",
            "queueTranscriptOnly",
            "toolUseResult",
            "promptId",
            "origin",
            "isApiErrorMessage",
            "stop_reason",
        ] {
            if let Some(x) = v.get(f) {
                let shown = match f {
                    "entrypoint"
                    | "userType"
                    | "isSidechain"
                    | "isMeta"
                    | "permissionMode"
                    | "queueTranscriptOnly" => x.to_string(),
                    "origin" => x
                        .get("kind")
                        .map_or_else(|| "obj".into(), std::string::ToString::to_string),
                    _ => "present".into(),
                };
                bump(&mut fields, format!("{f}={shown}"));
            }
        }
        if let Some(obj) = v.as_object() {
            for k in obj.keys() {
                bump(keys_by_type.entry(ty.to_owned()).or_default(), k.clone());
            }
        }
        if line.contains("<task-notification>") {
            notif_carriers += 1;
        }
        // Local-command classification on its own instance, so the
        // `parse_value` tracker is undisturbed.
        let is_local = probe_tracker.observe(&v);
        if is_local {
            local_cmd_lines.push(format!("{n} type={ty}"));
        }
        let ev = parse_value(&v, &mut in_turn, &mut parse_tracker);
        let mut made_event = false;
        if let Some(ev) = &ev {
            made_event = true;
            bump(&mut ev_hist, variant(ev));
            timeline.push(format!("  L{n:<4} {}", describe(ev)));
        }
        let actions = extractor.ingest(&v);
        for a in &actions {
            let tool = serde_json::from_str::<Value>(&a.payload)
                .ok()
                .and_then(|p| p.get("tool").and_then(Value::as_str).map(str::to_owned));
            let k = match (a.kind, tool) {
                ("tool_call", Some(t)) => format!("tool_call/{t}"),
                (k, _) => k.to_owned(),
            };
            action_lines.push(format!("  L{n:<4} {k}"));
            bump(&mut action_hist, k);
        }
        let bg_t = bg.observe(&v);
        for t in &bg_t {
            bg_lines.push(
                format!("  L{n:<4} {t:?}")
                    .chars()
                    .take(220)
                    .collect::<String>(),
            );
        }
        let e = produced.entry(ty.to_owned()).or_default();
        e.0 += usize::from(made_event);
        e.1 += actions.len() + bg_t.len();
    }

    p!(
        out,
        "== 1. ROW HISTOGRAM ({} lines, {bad_json} unparseable) ==",
        lines.len()
    );
    dump_hist(out, "type[/subtype]:", &types);
    dump_hist(out, "rows mapping to Row::Other (by type):", &other_types);
    dump_hist(out, "version:", &versions);
    dump_hist(out, "selected fields (value or presence):", &fields);
    p!(out, "keys per type:");
    for (t, ks) in &keys_by_type {
        let list: Vec<String> = ks.iter().map(|(k, c)| format!("{k}:{c}")).collect();
        p!(out, "  {t}: {}", list.join(" "));
    }
    p!(
        out,
        "\n== 2. EVENT TIMELINE (per-line parse_value, main file) =="
    );
    for l in &timeline {
        p!(out, "{l}");
    }
    dump_hist(out, "\n== 3a. ClaudeEvent variants (per-line) ==", &ev_hist);
    p!(
        out,
        "\n== 5. BACKGROUND (per-line, main file only; task-notification carriers by text: {notif_carriers}) =="
    );
    for l in &bg_lines {
        p!(out, "{l}");
    }
    p!(out, "\n== 6. ACTIONS (per-line ActionExtractor) ==");
    for l in &action_lines {
        p!(out, "{l}");
    }
    dump_hist(out, "action kinds:", &action_hist);
    for k in [
        "patch",
        "plan_change",
        "api_usage",
        "cost_state",
        "subagent_end",
        "background_end",
    ] {
        p!(
            out,
            "  count {k}: {}",
            action_hist.get(k).copied().unwrap_or(0)
        );
    }
    p!(
        out,
        "\n== 7. LOCAL-COMMAND TRACKER ({} rows) ==",
        local_cmd_lines.len()
    );
    for l in &local_cmd_lines {
        p!(out, "  L{l}");
    }
    p!(
        out,
        "\n== 8. TYPES THAT PRODUCED NO EVENT AND NO ACTION/BG TRANSITION =="
    );
    for (t, (e, a)) in &produced {
        if *e == 0 && *a == 0 {
            p!(out, "  {t}: {} rows", types.get(t).copied().unwrap_or(0));
        }
    }
}

/// Part 4a: per sidecar, per line.
fn subagent_report(out: &mut String, main: &Path) {
    p!(out, "\n== 4a. SUBAGENT SIDECARS (per-line) ==");
    for sc in sidecars(main) {
        let name = sc.file_name().map(|n| n.to_string_lossy().into_owned());
        let meta = read_subagent_meta(&sc);
        p!(
            out,
            "{}: meta parsed={} agentType={} description={}",
            name.unwrap_or_default(),
            meta.is_some(),
            meta.as_ref().is_some_and(|m| m.agent_type.is_some()),
            meta.as_ref().is_some_and(|m| m.description.is_some()),
        );
        let mut life = SubagentLifecycle::default();
        let mut bg = BackgroundTasks::default();
        let lines = read_lines(&sc);
        let mut types: BTreeMap<String, usize> = BTreeMap::new();
        for (i, l) in lines.iter().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(l) else {
                p!(out, "  L{} unparseable", i + 1);
                continue;
            };
            bump(
                &mut types,
                v.get("type").and_then(Value::as_str).unwrap_or("<none>"),
            );
            match life.observe(&v) {
                Some(SubagentTransition::Finished) => p!(out, "  L{} Finished", i + 1),
                Some(SubagentTransition::Reopened) => p!(out, "  L{} Reopened", i + 1),
                None => {}
            }
            for t in bg.observe(&v) {
                p!(out, "  L{} bg {t:?}", i + 1);
            }
        }
        p!(
            out,
            "  rows={} types={types:?} terminal={}",
            lines.len(),
            life.is_finished()
        );
    }
}

/// Part 2: the live tail.
fn live_report(out: &mut String, main: &Path) {
    let chunk: usize = std::env::var("SKEIN_TRANSCRIPT_PROBE_CHUNK")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let max: usize = std::env::var("SKEIN_TRANSCRIPT_PROBE_MAX")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(usize::MAX);

    // Merge main + sidecar rows by timestamp (lexicographic ISO).
    struct Item {
        ts: String,
        src: Option<usize>,
        line_no: usize,
        text: String,
    }
    let scs = sidecars(main);
    let mut items: Vec<Item> = Vec::new();
    let mut add = |src: Option<usize>, lines: Vec<String>| {
        let mut last = String::new();
        for (i, text) in lines.into_iter().enumerate() {
            if let Some(ts) = serde_json::from_str::<Value>(&text).ok().and_then(|v| {
                v.get("timestamp")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }) {
                // Keep each file's own row order: the SDK writes rows whose
                // timestamps go backwards, and a sort must not reorder them.
                if ts > last {
                    last = ts;
                }
            }
            items.push(Item {
                ts: last.clone(),
                src,
                line_no: i + 1,
                text,
            });
        }
    };
    add(None, read_lines(main));
    for (k, sc) in scs.iter().enumerate() {
        add(Some(k), read_lines(sc));
    }
    items.sort_by(|a, b| a.ts.cmp(&b.ts));
    items.truncate(max);

    let dir = TempDir::new().unwrap();
    let jsonl = dir.path().join("probe-session.jsonl");
    let db_path = dir.path().join("probe.db");
    let (_manager, rx) = make_persisting_adapter_with_events(jsonl.clone(), &db_path, "h1", "r1");
    let sub_dir = subagents_dir(&jsonl).unwrap();
    let sub_paths: Vec<PathBuf> = scs
        .iter()
        .map(|s| sub_dir.join(s.file_name().unwrap()))
        .collect();

    let mut timeline = Vec::new();
    let mut hist: BTreeMap<String, usize> = BTreeMap::new();
    let mut idx = 0;
    while idx < items.len() {
        let end = (idx + chunk).min(items.len());
        let mut label = Vec::new();
        for it in &items[idx..end] {
            let path = match it.src {
                None => jsonl.clone(),
                Some(k) => {
                    let p = sub_paths[k].clone();
                    if !p.exists() {
                        fs::create_dir_all(&sub_dir).unwrap();
                        let meta = scs[k].with_extension("meta.json");
                        if meta.exists() {
                            let _ = fs::copy(&meta, p.with_extension("meta.json"));
                        }
                    }
                    p
                }
            };
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .unwrap();
            writeln!(f, "{}", it.text).unwrap();
            f.sync_all().unwrap();
            label.push(match it.src {
                None => format!("main:L{}", it.line_no),
                Some(k) => format!("sub{k}:L{}", it.line_no),
            });
        }
        idx = end;
        thread::sleep(Duration::from_millis(150));
        while let Ok(ev) = rx.try_recv() {
            bump(&mut hist, variant(&ev));
            timeline.push(format!("  [{}] {}", label.join(","), describe(&ev)));
        }
    }
    thread::sleep(Duration::from_millis(600));
    while let Ok(ev) = rx.try_recv() {
        bump(&mut hist, variant(&ev));
        timeline.push(format!("  [tail] {}", describe(&ev)));
    }

    p!(
        out,
        "\n== 2b/4b/5b. LIVE TAIL EVENTS ({} merged rows fed, chunk {chunk}) ==",
        items.len()
    );
    for l in &timeline {
        p!(out, "{l}");
    }
    dump_hist(out, "\n== 3b. ClaudeEvent variants (live tail) ==", &hist);

    let db = crate::db::Database::open(&db_path).unwrap();
    let actions = db
        .recent_harness_actions_by_harness("h1", -1, 100_000)
        .unwrap();
    let mut ah: BTreeMap<String, usize> = BTreeMap::new();
    for a in &actions {
        let tool = serde_json::from_str::<Value>(&a.payload)
            .ok()
            .and_then(|p| p.get("tool").and_then(Value::as_str).map(str::to_owned));
        match (a.kind.as_str(), tool) {
            ("tool_call", Some(t)) => bump(&mut ah, format!("tool_call/{t}")),
            (k, _) => bump(&mut ah, k),
        }
    }
    dump_hist(
        out,
        "\n== 6b. persisted harness_actions (live tail) ==",
        &ah,
    );
}

#[test]
#[ignore = "diagnostic: set SKEIN_TRANSCRIPT_PROBE to a transcript path"]
fn transcript_probe() {
    let Ok(path) = std::env::var("SKEIN_TRANSCRIPT_PROBE") else {
        println!("SKEIN_TRANSCRIPT_PROBE not set; nothing to probe");
        return;
    };
    let main = PathBuf::from(path);
    let mut out = String::new();
    per_line_report(&mut out, &main);
    subagent_report(&mut out, &main);
    live_report(&mut out, &main);
    println!("{out}");
}
