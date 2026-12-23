//! The pass itself: every session transcript once, each response to one
//! owning harness.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

use skein_harness::claude::{
    AssistantRow, SessionFile, list_sessions, projects_dir, read_subagent_meta,
    subagent_id_from_path,
};

use super::UsageRebuildReport;
use super::harnesses::{self, Candidate};
use super::status::{self, Seen};
use super::transcript::{self, Transcript};
use crate::db::{Database, NewHarnessAction, Room};
use crate::harness_actions_claude::api_usage::api_usage_action;

/// Rows per insert, so one transaction never holds the db lock for long.
const BATCH: usize = 500;

/// How hard the pass may work: after each session file it sleeps as long as
/// the file took, at most `max_sleep`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pace {
    pub max_sleep: Duration,
}

struct Pass<'a> {
    db: &'a Database,
    harnesses: Vec<Candidate>,
    seen: Vec<Seen>,
    by_session: HashMap<String, Vec<usize>>,
    by_source: HashMap<String, Vec<usize>>,
    /// `message.id` of every usage row any harness has, candidate or not,
    /// plus those assigned by this pass: a response is counted once, however
    /// many harnesses shared the conversation.
    recorded: HashSet<String>,
    /// Request ids of responses left to the live tail.
    deferred_requests: HashSet<String>,
    now_ms: i64,
    room_alive: &'a dyn Fn(&str) -> bool,
    report: UsageRebuildReport,
}

/// Run the pass over `rooms` and the transcripts under `home`. With no
/// harness to cover it does nothing. It never marks itself done: the caller
/// decides from the report.
///
/// # Errors
/// The database failed, or the Claude projects folder exists but cannot be
/// listed.
pub(super) fn rebuild(
    db: &Database,
    rooms: &[Room],
    home: &Path,
    now_ms: i64,
    pace: Pace,
    room_alive: &dyn Fn(&str) -> bool,
) -> Result<UsageRebuildReport, String> {
    let reader = db.usage_reader()?;
    let harnesses = harnesses::collect(rooms, &reader)?;
    if harnesses.is_empty() {
        return Ok(UsageRebuildReport::default());
    }
    let mut by_session: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_source: HashMap<String, Vec<usize>> = HashMap::new();
    let mut recorded = HashSet::new();
    for (i, h) in harnesses.iter().enumerate() {
        if let Some(session) = &h.session_id {
            by_session.entry(session.clone()).or_default().push(i);
        }
        for source in reader.transcript_sources(&h.id)? {
            by_source.entry(source).or_default().push(i);
        }
    }
    for (id, _) in reader.harness_ids()? {
        recorded.extend(reader.usage_sources(&id)?);
    }
    // `list_sessions` reads a folder it cannot list as empty.
    if let Err(e) = std::fs::read_dir(projects_dir(home))
        && e.kind() != ErrorKind::NotFound
    {
        return Err(format!("listing the Claude projects folder: {e}"));
    }
    let mut pass = Pass {
        db,
        seen: harnesses.iter().map(|_| Seen::default()).collect(),
        report: UsageRebuildReport {
            harnesses: harnesses.len(),
            ..UsageRebuildReport::default()
        },
        harnesses,
        by_session,
        by_source,
        recorded,
        deferred_requests: HashSet::new(),
        now_ms,
        room_alive,
    };

    let mut sessions = list_sessions(home);
    sessions.sort_by(|a, b| a.path.cmp(&b.path));
    for session in &sessions {
        let started = Instant::now();
        pass.session(session)?;
        let pause = started.elapsed().min(pace.max_sleep);
        if !pause.is_zero() {
            std::thread::sleep(pause);
        }
    }

    pass.report.incomplete = status::save(
        db,
        &reader,
        &pass.harnesses,
        &pass.seen,
        &pass.deferred_requests,
        now_ms,
        room_alive,
    )?;
    Ok(pass.report)
}

impl Pass<'_> {
    fn session(&mut self, session: &SessionFile) -> Result<(), String> {
        let named = self.by_session.get(&session.session_id);
        let mut owners: BTreeSet<usize> = named.into_iter().flatten().copied().collect();
        let main = transcript::read(&session.path, true, self.now_ms);
        if let Ok(main) = &main {
            for uuid in &main.uuids {
                owners.extend(self.by_source.get(uuid).into_iter().flatten().copied());
            }
        }
        if owners.is_empty() {
            return Ok(());
        }
        self.report.transcripts += 1;
        for &i in &owners {
            self.seen[i].found = true;
        }

        let mut rows: HashMap<usize, Vec<NewHarnessAction>> = HashMap::new();
        match main {
            Ok(main) => self.assign(&session.session_id, &owners, main, None, &mut rows),
            Err(_) => self.unreadable(&owners),
        }
        for path in session.subagent_files() {
            let Some(agent_id) = subagent_id_from_path(&path) else {
                continue;
            };
            match transcript::read(&path, false, self.now_ms) {
                Ok(sub) => {
                    let agent_type = read_subagent_meta(&path).and_then(|m| m.agent_type);
                    let agent = Some((agent_id.as_str(), agent_type.as_deref()));
                    self.assign(&session.session_id, &owners, sub, agent, &mut rows);
                }
                Err(_) => self.unreadable(&owners),
            }
        }
        self.insert(&rows)
    }

    fn unreadable(&mut self, owners: &BTreeSet<usize>) {
        self.report.unreadable_files += 1;
        for &i in owners {
            self.seen[i].unreadable = true;
        }
    }

    /// Give each response of one file to its owner, if it is not recorded.
    fn assign(
        &mut self,
        session_id: &str,
        owners: &BTreeSet<usize>,
        file: Transcript,
        agent: Option<(&str, Option<&str>)>,
        rows: &mut HashMap<usize, Vec<NewHarnessAction>>,
    ) {
        if let Some(last) = file.deferred {
            self.report.deferred += 1;
            self.deferred_requests.extend(last.request_id);
            for &i in owners {
                self.seen[i].covered = true;
            }
        }
        for response in file.responses {
            let action = api_usage_action(&response, agent);
            // A row with no source is not deduped, so a second run would add
            // it again.
            let Some(source) = action.source.clone() else {
                continue;
            };
            let owner = self.owner(session_id, owners, &response);
            if self.recorded.contains(&source) {
                for &i in owners {
                    self.seen[i].covered = true;
                }
                continue;
            }
            let Some(owner) = owner else {
                continue;
            };
            self.recorded.insert(source);
            for &i in owners {
                self.seen[i].covered |= i != owner;
            }
            rows.entry(owner).or_default().push(NewHarnessAction {
                timestamp_ms: action.timestamp_ms,
                kind: action.kind,
                payload: action.payload,
                source: action.source,
            });
        }
    }

    /// The owner that started last before the response; on a tie the one
    /// whose record names the session, then the smallest id.
    fn owner(
        &self,
        session_id: &str,
        owners: &BTreeSet<usize>,
        response: &AssistantRow,
    ) -> Option<usize> {
        let at = response.timestamp_ms?;
        owners
            .iter()
            .filter_map(|&i| {
                let h = &self.harnesses[i];
                let start = h.start_ms.filter(|&start| start <= at)?;
                let named = h.session_id.as_deref() == Some(session_id);
                Some(((start, named, Reverse(h.id.as_str())), i))
            })
            .max_by_key(|(key, _)| *key)
            .map(|(_, i)| i)
    }

    fn insert(&mut self, rows: &HashMap<usize, Vec<NewHarnessAction>>) -> Result<(), String> {
        for (&i, rows) in rows {
            let h = &self.harnesses[i];
            if !(self.room_alive)(&h.room_id) {
                continue;
            }
            for batch in rows.chunks(BATCH) {
                self.report.rows_written +=
                    self.db
                        .record_harness_actions(&h.id, &h.room_id, Some("claude"), batch)?;
            }
        }
        Ok(())
    }
}
