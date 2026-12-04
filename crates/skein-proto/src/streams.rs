//! The items of a per-call stream (#796): what a streaming command pushes
//! back to its caller while the call is open. Pure data; the daemon's
//! producers and the Tauri shell's sinks use these through re-exports at
//! their old paths. On the socket they cross as `StreamJson`/`StreamBytes`
//! frames, through the codecs in `wire::stream`.

use serde::{Deserialize, Serialize};

/// Which tool started a background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    Bash,
    #[serde(rename = "powershell")]
    PowerShell,
    Monitor,
}

/// How a background task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    Completed,
    Failed,
    Killed,
    /// `<status>stopped</status>`, which Claude Code writes itself for
    /// every task a previous session left behind (recon §Q1,
    /// "Session-restart synthetic").
    Stopped,
    /// A Monitor passed its deadline; it is told from an event only by
    /// the event text.
    Expired,
    /// The agent called `TaskStop`, which writes no notification.
    TaskStopped,
    /// The subagent that launched the task exited. The adapter ends its
    /// tasks this way; it can't know whether they finished.
    SubagentEnded,
    /// A `<status>` value this parser doesn't know. Terminal on purpose:
    /// "unknown, not running" beats a leaked running entry.
    Unknown,
}

/// Events the PTY reader thread streams to the frontend. Tagged so the
/// JS side can branch on `kind`: `data` chunks become terminal output,
/// `exit` triggers the "Press Enter for shell, R to retry" UX.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PtyEvent {
    Data {
        chunk: String,
    },
    Exit {
        code: Option<u32>,
    },
    /// The grid size a frame stream is drawn at. Frames mode only: sent on
    /// attach and before the redraw of a size change.
    Grid {
        rows: u16,
        cols: u16,
    },
}

/// Semantic events emitted to the frontend. Mirrors the shape of
/// `ClaudeEvent` so the translator in `harnessEvents.ts` can keep
/// the same policy structure.
///
/// We keep this slightly richer than the state machine needs today —
/// `SessionCreated` carries the sessionID so the frontend can take
/// over session-id capture from chapter 5's sqlite snapshot-poll.
/// L7 (cross-harness activity feed) will want `ToolUseStart` /
/// `MessageDelta` for the "h1b just used the Edit tool" line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpencodeEvent {
    /// SSE connected. Fires on every successful (re)connect, not just
    /// the first; the frontend relies on that to re-arm the
    /// authoritative source that `SessionEnd` detached.
    Connected,
    /// Assumed-idle baseline emitted after each (re)connect. Not an
    /// observed transition: opencode sends no baseline, so this is a
    /// guess the frontend applies quietly (no notification), unlike a
    /// real `session.status idle`, which stays `SessionIdle`.
    SessionBaselineIdle,
    /// opencode created a session in-process. Frontend uses
    /// `session_id` to capture the auto-allocated id for resume
    /// (replaces the chapter 5 sqlite snapshot-poll path).
    ///
    /// `parent_id` is `/event`'s own root/child signal (#116): a
    /// subagent (task-tool) child session always carries its parent's
    /// id here; a root session never does. Carried verbatim — `null`
    /// on the wire, not omitted — so the frontend can tell "root" from
    /// "we don't know yet" without a second round trip.
    SessionCreated {
        session_id: String,
        parent_id: Option<String>,
    },
    /// A user-role message landed in a session known to be a ROOT
    /// (#116). The frontend's cue to follow opencode's own `/new` and
    /// in-TUI `/sessions` picker switches onto the resumed/new session
    /// — the picker publishes nothing to `/event` itself
    /// (sst/opencode#5409), so the first observable sign of a switch
    /// is this user message. Never fires for a subagent's own child
    /// session, which also gets user-role messages but must never be
    /// followed. Independent of `UserMessageAgent` below — this fires
    /// whether or not opencode stamped an `agent`/`mode` field.
    RootSessionPrompted { session_id: String },
    /// `session.status` with `status.type === "busy"`.
    SessionBusy,
    /// `session.status` with `status.type === "idle"`. The "Claude
    /// is done, awaiting user" signal.
    SessionIdle,
    /// Streaming model output. Aggregated by the frontend — many
    /// per turn, treated as "still running."
    MessageDelta,
    /// Tool call started. Currently unused for state policy; will
    /// power the L7 activity feed.
    ToolUseStart { name: String },
    /// A user message was recorded, and opencode stamped it with the
    /// agent it was sent to (#248). The closest thing opencode exposes to
    /// "which agent is this harness on": the user can switch agent
    /// mid-session (Tab, `switch_agent`, `@` mentions), and every user
    /// message records the one selected when it was sent.
    ///
    /// User messages only. An assistant message reports the agent that
    /// *produced* it, and a compaction turn reports `compaction` — which
    /// is not an agent anyone picked. `session_id` is carried because
    /// `/event` is instance-wide: a subagent's child session reports its
    /// own agent on the same stream, and only the frontend knows which
    /// session is the harness's own.
    UserMessageAgent { session_id: String, agent: String },
    /// A permission dialog opened for a tool call — opencode's
    /// equivalent of Claude Code's `PermissionRequest` hook (#86). The
    /// harness is blocked until the user answers. Not filtered by
    /// session: a subagent's child session blocks the same turn just as
    /// much as the harness's own.
    PermissionAsked {
        request_id: String,
        session_id: String,
    },
    /// The dialog above was answered — `allow`, `deny` or `once` all
    /// land here, since all three unblock the harness the same way.
    PermissionReplied {
        request_id: String,
        session_id: String,
    },
    /// opencode's `question` tool blocked mid-turn on user input.
    /// Distinct from a permission dialog (a different tool, no
    /// allow/deny/patterns), but the same "harness cannot proceed"
    /// consequence for the activity phase.
    QuestionAsked {
        request_id: String,
        session_id: String,
    },
    /// The question above was answered (`question.replied`) or
    /// dismissed (`question.rejected`) — both unblock the harness, so
    /// both collapse to one event here.
    QuestionResolved {
        request_id: String,
        session_id: String,
    },
    /// Server disconnected after a successful connect. Frontend
    /// falls back to L2a until the next reconnect succeeds. Initial
    /// cold-connect failures don't fire this — that case is normal
    /// while opencode is still binding its port.
    SessionEnd,
}

/// Semantic events emitted to the frontend. The translator in
/// `harnessEvents.ts` maps these to phase calls. We deliberately keep
/// this slightly *richer* than what the state machine needs today —
/// L7 (cross-harness activity feed) will want `ToolUseStart` /
/// `ToolUseResult` for "h1b just used the Edit tool" lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClaudeEvent {
    /// Start of a new assistant turn. We coalesce the many `assistant`
    /// rows that make up a single turn (one per streamed chunk) into a
    /// single start event — the policy layer doesn't need to see every
    /// chunk to know Claude is `running`.
    AssistantTurn,
    /// Claude initiated a tool call. Carries the tool name so the
    /// activity feed (L7) can display it.
    ToolUseStart { name: String },
    /// Tool finished and the result was appended to the session.
    ToolUseResult,
    /// User-authored message arrived (typed prompt, not a tool result).
    ///
    /// `task_notification` (#445) is true when the row is a
    /// `<task-notification>` Claude Code wrote itself (a background
    /// task's end, a Monitor line), not something the user typed — read
    /// with `skein_harness::claude::background::task_notification_text`,
    /// the same test the background tracker uses. The phase is the same
    /// either way (still `running`); the flag is for the consumer that
    /// needs to tell the two apart (#446).
    UserPrompt { task_notification: bool },
    /// Claude finished its turn and is awaiting the next user prompt.
    /// This is the "waiting on input" signal.
    AwaitingPrompt,
    /// User attached a file or pasted content.
    Attachment,
    /// Session log was deleted or otherwise vanished — fall back to
    /// L2a heuristics.
    SessionEnd,
    /// A subagent transcript began (or resumed): a new
    /// `agent-<id>.jsonl` appeared under the session's `subagents`
    /// dir, or one that had already finished got more rows after its
    /// terminal row (a follow-up delegation to the same id, which
    /// flips it live again). `agent_type`/`description` come from the
    /// `agent-<id>.meta.json` sidecar when it exists and parses;
    /// `None` otherwise. `initial` is `true` only for the batch seeded
    /// from disk at attach time (`attach_at`'s `initial_subagent_starts`)
    /// — a transcript that already existed, with no terminal
    /// `stop_reason`, belongs to a Claude process that died with the
    /// PTY it ran in (PTYs die with Skein; `claude_events_attach` runs
    /// once per spawn), so it can never still be running. `false` is
    /// everything a live watcher tick discovers afterwards, which can
    /// be. #277 needs the distinction to avoid deferring a harness's
    /// "done" notification for the ceiling's whole duration after
    /// every restart on account of subagents that are already dead.
    SubagentStart {
        agent_id: String,
        agent_type: Option<String>,
        description: Option<String>,
        initial: bool,
    },
    /// The `agent-<id>.meta.json` sidecar was missing or half-written
    /// when the subagent was first seen and has since supplied a label
    /// field that was unknown (#497). Carries the full current label;
    /// never a start, so it is not a work signal.
    SubagentLabel {
        agent_id: String,
        agent_type: Option<String>,
        description: Option<String>,
    },
    /// A tool call inside a subagent's own turn just returned a
    /// result. This exists so a permission dialog a *subagent* opened
    /// can be cleared (epic #298 — today the badge stays stuck until
    /// the whole subagent finishes). It must never be read as a
    /// parent-harness phase change: it says nothing about the main
    /// session's own state.
    SubagentToolResult { agent_id: String },
    /// A subagent's transcript ended — an assistant row with a terminal
    /// `stop_reason`, or (#440) the `tool_result` of its `SubagentHandback`
    /// call (see `skein_harness::claude::SubagentLifecycle`). A subagent
    /// has no user to await, so the end of its turn IS its exit. The
    /// handback's result, not its `tool_use`, is the exit: only then is
    /// the report delivered, and Claude marks that row `toolEndsTurn`.
    SubagentEnd {
        agent_id: String,
        agent_type: Option<String>,
        description: Option<String>,
    },
    /// A background `Bash` / `PowerShell` command or `Monitor` started
    /// (#445, slice S2 of #439): its `tool_use` joined to a `tool_result`
    /// carrying the task id (`skein_harness::claude::background`).
    /// `agent_id` names the subagent that launched it, `None` for the
    /// main session. `initial` mirrors `SubagentStart.initial`: true
    /// only for the batch re-derived from disk at attach time, where a
    /// task still outstanding belongs to a process that died with the
    /// PTY it ran in; false for everything a live tick discovers.
    BackgroundStart {
        task_id: String,
        tool_use_id: String,
        task_kind: BackgroundKind,
        description: Option<String>,
        command: Option<String>,
        timeout_ms: Option<u64>,
        persistent: bool,
        auto_backgrounded: bool,
        agent_id: Option<String>,
        initial: bool,
    },
    /// A background task ended: a terminal notification, a `TaskStop`
    /// result, a Monitor deadline the adapter swept, or (status
    /// `subagent_ended`) the launching subagent exiting, in which case
    /// Skein can't know whether it finished.
    BackgroundEnd {
        task_id: String,
        task_kind: BackgroundKind,
        agent_id: Option<String>,
        status: OutcomeStatus,
        exit_code: Option<i32>,
    },
    /// The Claude Code version that wrote a main-transcript row (#491).
    /// Sent once at attach for the newest row that has one, then on each
    /// live change (and for the first live row after an attach).
    /// `timestamp_ms` is the row's own time, so the consumer can tell a
    /// live row from the attach seed.
    CliVersion {
        version: String,
        timestamp_ms: Option<i64>,
    },
}

#[cfg(test)]
mod tests;
