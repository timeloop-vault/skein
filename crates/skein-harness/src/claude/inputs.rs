//! Everything a user asked in a session, uncut (#1128).
//!
//! [`inputs`] reads one main transcript and returns, in file order, the
//! prompts (typed or queued), slash commands, the answers to questions,
//! every tool result (which is how mail and other tool-delivered asks
//! arrive) and the compaction markers. Unlike [`rows`](super::rows) it
//! reports the lines it could not parse and returns an I/O error instead of
//! a short list, because a caller must be able to say that a result is
//! incomplete.
//!
//! Sidechain, `isMeta`, `queueTranscriptOnly`, peer and task-notification
//! rows are excluded, except that a compaction marker counts when `isMeta`.
//!
//! # Evidence
//!
//! Counts over 977 real transcripts (Claude Code 2.1.3xx, December 2026):
//!
//! - 137 human queued prompts, all with a `source_uuid`. None of those ids
//!   was the `uuid` of any `user` row; they match only the `commandUuid` of
//!   the `queue-operation` row.
//! - 31 slash-command rows, 2 of them with arguments.
//! - 35 interrupt-marker rows, in two forms: `[Request interrupted by user]`
//!   and `[Request interrupted by user for tool use]`.
//! - 9 results replaced by the oversized-MCP pointer
//!   (`Error: result (N characters) exceeds maximum allowed tokens. Output
//!   has been saved to <path>`), none with `is_error`.
//! - No `isCompactSummary` row and no `compact_boundary` row was found, so
//!   both compaction shapes are **unverified**.
//!
//! Measured separately, over 997 main transcripts (December 2026):
//!
//! - 80 `user` rows without `origin` start with `<`: `command-name` (30),
//!   `local-command-stdout` (28), `bash-input` (11) and `bash-stdout` (11,
//!   closing with `bash-stderr`). None is a typed prompt.
//! - 8 annotations have a `preview`, each equal to the picked option's own
//!   `preview`. All are single-select, so multi-select is **unverified**.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::prompt::prompt_text_any_tag;
use super::{is_queue_transcript_only, is_sidechain};
use crate::time::parse_iso8601_ms;

/// What [`inputs`] read from one transcript.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionInputs {
    /// In file order.
    pub items: Vec<InputItem>,
    /// Non-blank lines that are not a UTF-8 JSON object, a half-written
    /// last line included.
    pub unparsed_lines: usize,
}

impl SessionInputs {
    /// Whether every line was parsed.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.unparsed_lines == 0
    }
}

/// One input, with the fields of the row it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputItem {
    pub uuid: Option<String>,
    pub timestamp_ms: Option<i64>,
    /// The row's own `cwd`.
    pub cwd: Option<String>,
    pub kind: InputKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputKind {
    /// A submitted prompt. The rows are those of
    /// [`user_prompt_text`](super::prompt::user_prompt_text), with these
    /// differences: a slash command is a [`InputKind::Command`] (also when
    /// its `origin.kind` is `human`); a prompt of images only is included,
    /// with empty `text`, when `origin` is absent or `human`; and a row that
    /// is nothing but an interrupt marker is left out, since those are not
    /// the user's words. A prompt without `origin` that starts with `<` is
    /// returned unless it is wholly a known harness tag row, so a row with an
    /// unknown harness tag would read as a prompt.
    Prompt {
        text: String,
        origin_kind: Option<String>,
        prompt_source: Option<String>,
        /// Number of `image` blocks sent with the text.
        images: usize,
    },
    /// A slash command: a `user` row starting `<command-name>` or
    /// `<command-message>` and ending with a closing `command-name`,
    /// `command-message` or `command-args` tag, with `origin` absent or
    /// `human`.
    Command {
        /// As written, with its `/`.
        name: String,
        /// What was typed after the name, trimmed; empty when there is none.
        args: String,
        /// Number of `image` blocks sent with the command.
        images: usize,
    },
    /// A message typed while the agent was busy, from its `queued_command`
    /// attachment. Dropped when a [`InputKind::Prompt`] has `source_uuid`
    /// as its `uuid`; equal text alone never drops it, since the same words
    /// sent twice are two asks.
    QueuedPrompt {
        text: String,
        source_uuid: Option<String>,
        images: usize,
    },
    /// The user's answers to a question dialog. A declined question has no
    /// structured answer and reads as a [`InputKind::ToolResult`].
    QuestionAnswer {
        tool_use_id: Option<String>,
        questions: Vec<AnsweredQuestion>,
        /// Free text typed instead of picking an option, from
        /// `toolUseResult.response`. The field comes from Claude Code's
        /// output schema and was not seen in local transcripts
        /// (**unverified**).
        response: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        /// `None` when no earlier `tool_use` block has this id.
        name: Option<String>,
        /// The `tool_use` input; `Null` when none was found.
        input: Value,
        /// The string content, or the `text` blocks joined with `\n`. Other
        /// blocks (`image`, `tool_reference`, ...) carry no text and are
        /// skipped.
        text: String,
        is_error: bool,
        /// Claude Code saved the result to a file and `text` only points
        /// at it: a `<persisted-output>` block, or, for an oversized MCP
        /// result, `Error: result (N characters...) exceeds maximum allowed
        /// tokens. Output has been saved to <path>`.
        persisted: bool,
    },
    /// The conversation was compacted here. The summary is not an input.
    /// Both row shapes are unverified, see the module docs.
    Compaction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredQuestion {
    pub question: String,
    pub header: Option<String>,
    /// Empty when the question was not answered.
    pub answers: Vec<String>,
    pub notes: Option<String>,
    /// The picked option's preview, from `annotations[question].preview`.
    pub preview: Option<String>,
}

/// Read every user input of the transcript at `path`.
///
/// # Errors
///
/// When the file cannot be opened or reading it fails part way.
pub fn inputs(path: &Path) -> io::Result<SessionInputs> {
    read(BufReader::new(fs::File::open(path)?))
}

fn read(reader: impl BufRead) -> io::Result<SessionInputs> {
    let mut out = SessionInputs::default();
    let mut tool_uses = ToolUses::new();
    // Split on raw bytes so one non-UTF-8 line is counted on its own.
    for line in reader.split(b'\n') {
        let line = line?;
        if line.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice::<Value>(&line) {
            Ok(row) if row.is_object() => push_row(&row, &mut tool_uses, &mut out.items),
            _ => out.unparsed_lines += 1,
        }
    }
    drop_queued_duplicates(&mut out.items);
    Ok(out)
}

/// `tool_use` id to the tool's name and input.
type ToolUses = HashMap<String, (Option<String>, Value)>;

fn push_row(row: &Value, tool_uses: &mut ToolUses, items: &mut Vec<InputItem>) {
    let kinds = match row.get("type").and_then(Value::as_str) {
        Some("assistant") => {
            remember_tool_uses(row, tool_uses);
            return;
        }
        Some("user") => user_kinds(row, tool_uses),
        Some("attachment") => queued_prompt(row).into_iter().collect(),
        Some("system")
            if str_of(row, "subtype") == Some("compact_boundary") && !is_sidechain(row) =>
        {
            vec![InputKind::Compaction]
        }
        _ => return,
    };
    items.extend(kinds.into_iter().map(|kind| InputItem {
        uuid: owned(row, "uuid"),
        timestamp_ms: str_of(row, "timestamp").and_then(parse_iso8601_ms),
        cwd: owned(row, "cwd"),
        kind,
    }));
}

fn remember_tool_uses(row: &Value, tool_uses: &mut ToolUses) {
    for block in blocks_of_type(row.pointer("/message/content"), "tool_use") {
        if let Some(id) = owned(block, "id") {
            let input = block.get("input").cloned().unwrap_or_default();
            tool_uses.insert(id, (owned(block, "name"), input));
        }
    }
}

fn user_kinds(row: &Value, tool_uses: &ToolUses) -> Vec<InputKind> {
    if is_sidechain(row) || is_queue_transcript_only(row) {
        return Vec::new();
    }
    if is_true(row, "isCompactSummary") {
        return vec![InputKind::Compaction];
    }
    let origin_kind = row.pointer("/origin/kind").and_then(Value::as_str);
    if is_true(row, "isMeta") || matches!(origin_kind, Some("peer" | "task-notification")) {
        return Vec::new();
    }
    let mut results = blocks_of_type(row.pointer("/message/content"), "tool_result").peekable();
    let tool_use_result = row.get("toolUseResult");
    if tool_use_result.is_none() && results.peek().is_none() {
        return typed(row).into_iter().collect();
    }
    let tool_use_id = results.peek().and_then(|b| owned(b, "tool_use_id"));
    let asked_by_dialog = tool_use_id
        .as_ref()
        .and_then(|id| tool_uses.get(id))
        .and_then(|(name, _)| name.as_deref())
        .is_none_or(|name| name == "AskUserQuestion");
    if asked_by_dialog
        && let Some(result) = tool_use_result
        && let Some(questions) = result.get("questions").and_then(Value::as_array)
    {
        return vec![InputKind::QuestionAnswer {
            tool_use_id,
            questions: questions.iter().map(|q| answered(q, result)).collect(),
            response: owned(result, "response"),
        }];
    }
    results.map(|b| tool_result(b, tool_uses)).collect()
}

/// What the user sent with a `user` row that carries no tool result.
fn typed(row: &Value) -> Option<InputKind> {
    let content = row.pointer("/message/content");
    let raw = text_of(content);
    let images = blocks_of_type(content, "image").count();
    let origin_kind = row.pointer("/origin/kind").and_then(Value::as_str);
    let human = row.get("origin").is_none() || origin_kind == Some("human");
    if human && let Some(command) = slash_command(&raw, images) {
        return Some(command);
    }
    let text = match prompt_text_any_tag(row) {
        Some(text) if is_interrupt_marker(&text) => return None,
        Some(text) if row.get("origin").is_none() && is_harness_text(&text) => return None,
        Some(text) => text,
        None if human && images > 0 && raw.trim().is_empty() => String::new(),
        None => return None,
    };
    Some(InputKind::Prompt {
        text,
        origin_kind: origin_kind.map(str::to_owned),
        prompt_source: owned(row, "promptSource"),
        images,
    })
}

fn slash_command(text: &str, images: usize) -> Option<InputKind> {
    let start = text.trim();
    let opens = ["<command-name>", "<command-message>"];
    let closes = ["</command-name>", "</command-message>", "</command-args>"];
    // Both ends: a prompt may start with a quoted tag and go on in prose.
    if !opens.iter().any(|t| start.starts_with(t)) || !closes.iter().any(|t| start.ends_with(t)) {
        return None;
    }
    let (name, _) = start
        .split_once("<command-name>")?
        .1
        .split_once("</command-name>")?;
    // Up to the last closing tag: the typed text may contain one.
    let args = start
        .split_once("<command-args>")
        .and_then(|(_, rest)| rest.rsplit_once("</command-args>"))
        .map_or("", |(args, _)| args.trim());
    Some(InputKind::Command {
        name: name.to_owned(),
        args: args.to_owned(),
        images,
    })
}

/// Tags of the rows Claude Code writes itself. Only `command-name`,
/// `local-command-stdout`, `bash-input`, `bash-stdout` and `bash-stderr` were
/// seen on rows without `origin`.
const HARNESS_TAGS: [&str; 14] = [
    "command-name",
    "command-message",
    "command-args",
    "local-command-stdout",
    "local-command-stderr",
    "local-command-caveat",
    "bash-input",
    "bash-stdout",
    "bash-stderr",
    "task-notification",
    "system-reminder",
    "teammate-message",
    "cross-session-message",
    "skill-format",
];

/// Whether the whole of `text` is one or more harness elements, with only
/// whitespace between them. A user may paste harness tags with prose around or
/// between them, and that is a prompt.
fn is_harness_text(text: &str) -> bool {
    let mut rest = text.trim();
    loop {
        let Some(after) = after_harness_element(rest) else {
            return false;
        };
        rest = after.trim_start();
        if rest.is_empty() {
            return true;
        }
    }
}

/// What follows the harness element `text` starts with, up to the first
/// closing tag of its name.
fn after_harness_element(text: &str) -> Option<&str> {
    let tag = text.strip_prefix('<')?;
    let (name, attributes) = HARNESS_TAGS.iter().find_map(|&name| {
        let rest = tag.strip_prefix(name)?;
        rest.starts_with(|c: char| c == '>' || c.is_whitespace())
            .then_some((name, rest))
    })?;
    let (_, body) = attributes.split_once('>')?;
    let (_, after) = body.split_once(&format!("</{name}>"))?;
    Some(after)
}

fn is_interrupt_marker(text: &str) -> bool {
    matches!(
        text.trim(),
        "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
    )
}

fn answered(question: &Value, result: &Value) -> AnsweredQuestion {
    let text = owned(question, "question").unwrap_or_default();
    let of_question = |key: &str| {
        result
            .get(key)
            .and_then(Value::as_object)
            .and_then(|map: &Map<String, Value>| map.get(&text))
    };
    let answers = match of_question("answers") {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(many)) => many
            .iter()
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    let annotation = of_question("annotations");
    let notes = annotation.and_then(|a| owned(a, "notes"));
    let preview = annotation.and_then(|a| owned(a, "preview"));
    AnsweredQuestion {
        header: owned(question, "header"),
        answers,
        notes,
        preview,
        question: text,
    }
}

fn tool_result(block: &Value, tool_uses: &ToolUses) -> InputKind {
    let tool_use_id = owned(block, "tool_use_id").unwrap_or_default();
    let (name, input) = tool_uses.get(&tool_use_id).cloned().unwrap_or_default();
    let text = text_of(block.get("content"));
    InputKind::ToolResult {
        persisted: is_persisted(&text),
        is_error: is_true(block, "is_error"),
        tool_use_id,
        name,
        input,
        text,
    }
}

fn is_persisted(text: &str) -> bool {
    let text = text.trim_start();
    let oversized = text.starts_with("Error: result (")
        && text.lines().next().is_some_and(|line| {
            line.contains("exceeds maximum allowed tokens") && line.contains("saved to")
        });
    oversized || text.starts_with("<persisted-output>")
}

fn queued_prompt(row: &Value) -> Option<InputKind> {
    let attachment = row.get("attachment")?;
    if str_of(attachment, "type") != Some("queued_command")
        || str_of(attachment, "commandMode") != Some("prompt")
        || attachment.pointer("/origin/kind").and_then(Value::as_str) != Some("human")
        || is_sidechain(row)
        || is_true(row, "isMeta")
        || is_true(row, "queueTranscriptOnly")
        || is_true(attachment, "isMeta")
    {
        return None;
    }
    let prompt = attachment.get("prompt");
    let mut text = text_of(prompt);
    let images = blocks_of_type(prompt, "image").count();
    if text.trim().is_empty() {
        if images == 0 {
            return None;
        }
        text.clear();
    }
    Some(InputKind::QueuedPrompt {
        text,
        source_uuid: owned(attachment, "source_uuid"),
        images,
    })
}

/// A queued prompt that also has its own `user` row is one ask.
fn drop_queued_duplicates(items: &mut Vec<InputItem>) {
    let prompts: HashSet<String> = items
        .iter()
        .filter(|i| matches!(i.kind, InputKind::Prompt { .. }))
        .filter_map(|i| i.uuid.clone())
        .collect();
    items.retain(|i| match &i.kind {
        InputKind::QueuedPrompt {
            source_uuid: Some(id),
            ..
        } => !prompts.contains(id),
        _ => true,
    });
}

/// A string as it is, or the `text` blocks of a list joined with `\n`.
fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        _ => blocks_of_type(content, "text")
            .filter_map(|b| str_of(b, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn blocks_of_type<'a>(
    content: Option<&'a Value>,
    kind: &'a str,
) -> impl Iterator<Item = &'a Value> {
    content
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |b| str_of(b, "type") == Some(kind))
}

fn str_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn owned(value: &Value, key: &str) -> Option<String> {
    str_of(value, key).map(str::to_owned)
}

fn is_true(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

#[cfg(test)]
mod tests;
