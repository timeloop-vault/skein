//! The argv to spawn, derived from the harness record at spawn time (#752).
//! The stored `cmd` text never decides resume-versus-fresh or
//! shell-versus-tool: the record's `launch`, `kind`, `session_id` and the
//! caller's existence probe do. Pure; the runner's `SpawnPlan::from_record`
//! calls it at every spawn.

use skein_proto::harness_kind::HarnessKind;
use skein_proto::harness_started::StartKind;
use skein_proto::rooms::Harness;

use super::{hermes_base, opencode_port_args, remote_argv, shell_argv, with_agent};

/// What to spawn and what the record should hold afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnArgv {
    pub cmd: Vec<String>,
    /// The session id the record should hold after this spawn. Differs from
    /// the stored one when an id was minted (Claude with none) or a stale one
    /// was dropped (opencode, Hermes).
    pub session_id: Option<String>,
    /// What this argv does with the conversation (#842): `Resumed` exactly
    /// when it carries a resume flag for a stored session, `Shell` for the
    /// shell launch, else `Fresh` (a `Missing` or `Unknown` probe answer, no
    /// id, Claude's `--session-id`, a kind with no sessions).
    pub start: StartKind,
}

fn non_empty(cmd: &[String]) -> Option<Vec<String>> {
    cmd.first().filter(|s| !s.is_empty()).map(|_| cmd.to_vec())
}

/// The answer of the spawn-time session probe (#846). A probe that could not
/// run is `Unknown`, which is not `Exists`: a resume flag is emitted only for
/// a session proven to exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeAnswer {
    /// The tool's own store has the session.
    Exists,
    /// The store was read and the session is not in it.
    Missing,
    /// The probe failed (no runtime, unreadable store): nothing is known.
    Unknown,
}

/// opencode/Hermes: `(id to pass as the resume flag, id the record keeps)`.
/// Only `Exists` resumes; `Missing` drops the stale id; `Unknown` starts fresh
/// but keeps the stored id, since a failed probe is no proof it is stale.
fn resume_and_kept(
    live_sid: Option<&str>,
    session_exists: impl FnOnce() -> ProbeAnswer,
) -> (Option<String>, Option<String>) {
    let Some(sid) = live_sid else {
        return (None, None);
    };
    match session_exists() {
        ProbeAnswer::Exists => (Some(sid.to_owned()), Some(sid.to_owned())),
        ProbeAnswer::Missing => (None, None),
        // Until session capture (`harness_session_report`) replaces it, the
        // record names a session the fresh process isn't using.
        ProbeAnswer::Unknown => (None, Some(sid.to_owned())),
    }
}

fn start_of(resumes: bool) -> StartKind {
    if resumes {
        StartKind::Resumed
    } else {
        StartKind::Fresh
    }
}

/// Derive the spawn argv for `h`, or `None` when there is nothing to spawn
/// (the caller refuses with "no cmd").
///
/// `session_exists` is called at most once, and only when a non-blank
/// session id is stored and the kind is Claude, opencode or Hermes.
/// Claude gets `--resume` only on `Exists`; `Missing` and `Unknown` both pass
/// `--session-id` with the stored id, because a wrong guess there at worst
/// refuses an id that is in use, while `--resume` on an id that was never
/// written always exits. opencode and Hermes resume only on `Exists`;
/// `Missing` and `Unknown` start fresh (`Missing` drops the stored id,
/// `Unknown` keeps it in the record).
///
/// No kind ever gets `--continue`, which can open another harness's
/// conversation.
#[must_use]
pub fn spawn_argv(
    h: &Harness,
    kind: HarnessKind,
    session_exists: impl FnOnce() -> ProbeAnswer,
    opencode_port: Option<u16>,
    mint_session_id: impl FnOnce() -> String,
) -> Option<SpawnArgv> {
    let stored = h.session_id.clone();
    if let Some(argv) = shell_argv(h) {
        return Some(SpawnArgv {
            cmd: non_empty(argv)?,
            session_id: stored,
            start: StartKind::Shell,
        });
    }
    let live_sid = h.session_id.as_deref().filter(|s| !s.trim().is_empty());
    match kind {
        HarnessKind::Claude => {
            let (flag, sid) = match live_sid {
                None => ("--session-id", mint_session_id()),
                Some(sid) if session_exists() == ProbeAnswer::Exists => {
                    ("--resume", sid.to_owned())
                }
                // No transcript, or the probe could not tell: the
                // pre-allocated id is assumed free.
                Some(sid) => ("--session-id", sid.to_owned()),
            };
            let cmd = with_agent(
                vec!["claude".to_owned(), flag.to_owned(), sid.clone()],
                h.agent.as_deref(),
            );
            Some(SpawnArgv {
                cmd,
                session_id: Some(sid),
                start: start_of(flag == "--resume"),
            })
        }
        HarnessKind::Opencode => {
            let mut cmd = vec!["opencode".to_owned()];
            if let Some(port) = opencode_port {
                cmd.extend(opencode_port_args(port));
            }
            let (resume, kept) = resume_and_kept(live_sid, session_exists);
            let start = start_of(resume.is_some());
            if let Some(sid) = resume {
                cmd.push("--session".to_owned());
                cmd.push(sid);
            }
            Some(SpawnArgv {
                cmd: with_agent(cmd, h.agent.as_deref()),
                session_id: kept,
                start,
            })
        }
        HarnessKind::Hermes => {
            let mut cmd = hermes_base(h.hermes_profile.as_deref());
            let (resume, kept) = resume_and_kept(live_sid, session_exists);
            let start = start_of(resume.is_some());
            if let Some(sid) = resume {
                cmd.push("--resume".to_owned());
                cmd.push(sid);
            }
            Some(SpawnArgv {
                cmd,
                session_id: kept,
                start,
            })
        }
        HarnessKind::Remote => {
            let cmd = h
                .remote
                .as_ref()
                .and_then(remote_argv)
                .or_else(|| h.cmd.clone())?;
            Some(SpawnArgv {
                cmd: non_empty(&cmd)?,
                session_id: stored,
                start: StartKind::Fresh,
            })
        }
        _ => Some(SpawnArgv {
            cmd: non_empty(h.cmd.as_deref()?)?,
            session_id: stored,
            start: StartKind::Fresh,
        }),
    }
}
