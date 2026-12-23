//! Cut-offs, missing and unreadable transcripts, and unfinished responses.

use std::fs;
use std::io::{self, BufReader, Read};

use super::super::transcript::parse;
use super::*;
use crate::db::UsageRebuildStatus;

fn rooms(session: Option<&str>) -> [Room; 1] {
    [room("r1", &[harness("h1", "claude", session)])]
}

fn check(fx: &Fx, status: UsageRebuildStatus, missing: u32, incomplete: bool) {
    let o = fx.outcome("h1");
    assert_eq!(
        (o.status, o.missing_turns, o.incomplete),
        (status, missing, incomplete)
    );
}

#[test]
fn responses_before_the_harness_began_are_skipped() {
    let fx = Fx::new();
    let old = [reply("old1", 10), closer(11), reply("old2", 20), closer(21)];
    let new = [reply("new", 200), closer(201)];
    let all: Vec<Value> = old.iter().chain(&new).cloned().collect();
    fx.session("s1", &all);
    // The backfilled rows are older than the harness's first event.
    fx.history("h1", "r1", &all);
    fx.event("h1", "r1", 100);

    assert_eq!(fx.run(&rooms(Some("s1"))).rows_written, 1);
    assert_eq!(fx.sources("h1"), ["msg_new"]);
    check(&fx, UsageRebuildStatus::Rebuilt, 0, false);
}

#[test]
fn a_missing_transcript_counts_the_turns_without_usage() {
    let fx = Fx::new();
    let turns = [reply("1", 10), closer(11), reply("2", 20), closer(21)];
    fx.history("h1", "r1", &turns);
    let report = fx.run(&rooms(Some("s_gone")));
    assert_eq!((report.rows_written, report.incomplete), (0, 1));
    check(&fx, UsageRebuildStatus::TranscriptMissing, 2, true);
}

#[test]
fn a_missing_transcript_with_all_usage_recorded_is_complete() {
    let fx = Fx::new();
    let turns = [reply("1", 10), closer(11)];
    let path = fx.session("s1", &turns);
    fx.history("h1", "r1", &turns);
    fx.run(&rooms(Some("s1")));
    fs::remove_file(path).unwrap();

    assert_eq!(fx.run(&rooms(Some("s1"))).incomplete, 0);
    check(&fx, UsageRebuildStatus::TranscriptMissing, 0, false);
}

#[test]
fn a_harness_with_no_session_id() {
    let fx = Fx::new();
    fx.history("h1", "r1", &[reply("1", 10)]);
    assert_eq!(fx.run(&rooms(None)).incomplete, 1);
    check(&fx, UsageRebuildStatus::NoSessionId, 1, true);
}

#[test]
fn a_harness_with_no_recorded_work_is_not_incomplete() {
    let fx = Fx::new();
    fx.event("h1", "r1", 1);
    assert_eq!(fx.run(&rooms(None)).incomplete, 0);
    check(&fx, UsageRebuildStatus::NoSessionId, 0, false);
}

#[test]
fn a_young_files_last_response_waits_until_the_file_settles() {
    let fx = Fx::new();
    let rows = [reply("1", 10)];
    let path = fx.session("s1", &rows);
    fx.history("h1", "r1", &rows);
    set_age(&path, NOW, 60_000);

    let young = fx.run(&rooms(Some("s1")));
    assert_eq!((young.rows_written, young.incomplete), (0, 0));
    check(&fx, UsageRebuildStatus::Rebuilt, 0, false);

    set_age(&path, NOW, HOUR_MS);
    assert_eq!(fx.run(&rooms(Some("s1"))).rows_written, 1);
    assert_eq!(fx.sources("h1"), ["msg_1"]);
}

#[test]
fn an_unreadable_subagent_file_does_not_stop_the_pass() {
    let fx = Fx::new();
    let rows = [reply("1", 10), closer(11)];
    fx.session("s1", &rows);
    fs::create_dir(fx.subagent_dir("s1").join("agent-x.jsonl")).unwrap();
    fx.subagent("s1", "y", "explore", &[sidechain(reply("sub", 20))]);
    fx.history("h1", "r1", &rows);

    let report = fx.run(&rooms(Some("s1")));
    assert_eq!((report.unreadable_files, report.rows_written), (1, 2));
    check(&fx, UsageRebuildStatus::Unreadable, 0, true);
    assert_eq!(report.incomplete, 1);
}

#[test]
fn every_deferred_file_is_counted() {
    let fx = Fx::new();
    let main = fx.session("s1", &[reply("1", 10)]);
    fx.subagent("s1", "a1", "explore", &[sidechain(reply("sub", 20))]);
    set_age(&main, NOW, 60_000);
    set_age(&fx.subagent_dir("s1").join("agent-a1.jsonl"), NOW, 60_000);
    fx.history("h1", "r1", &[reply("1", 10)]);
    assert_eq!(fx.run(&rooms(Some("s1"))).deferred, 2);
}

/// Yields its bytes, then fails.
struct Broken(&'static [u8]);

impl Read for Broken {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0.is_empty() {
            return Err(io::Error::other("broken"));
        }
        self.0.read(buf)
    }
}

#[test]
fn a_read_error_is_not_the_end_of_the_file() {
    let reader = BufReader::new(Broken(b"\xff\nnot json\n"));
    let err = parse(reader, true, true).err().expect("a read error");
    assert_eq!(err.to_string(), "broken");
}

#[test]
fn unparsable_lines_are_skipped() {
    let mut bytes = b"\xff\nnot json\n".to_vec();
    bytes.extend(reply("1", 10).to_string().into_bytes());
    let read = parse(bytes.as_slice(), true, true).unwrap();
    assert_eq!(read.responses.len(), 1);
}

#[test]
fn a_projects_folder_that_cannot_be_listed_fails_the_pass() {
    let fx = Fx::new();
    fx.history("h1", "r1", &[reply("1", 10)]);
    let claude = fx.home.path().join(".claude");
    // Absent: nothing to read, but not an error.
    assert_eq!(fx.run(&rooms(Some("s1"))).transcripts, 0);
    fs::create_dir(&claude).unwrap();
    fs::write(claude.join("projects"), "").unwrap();
    let pace = Pace {
        max_sleep: Duration::ZERO,
    };
    let err = rebuild(
        &fx.db,
        &rooms(Some("s1")),
        fx.home.path(),
        NOW,
        pace,
        &|_| true,
    )
    .unwrap_err();
    assert!(err.contains("projects folder"), "{err}");
}
