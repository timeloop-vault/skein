//! An `AskUserQuestion` form to Skein's questions, and the answers back to the
//! form's reply content (#1169). The shape is the pinned claude adapter's:
//! properties `question_N`, each with an optional free-text `question_N_custom`.
//!
//! Pure. Everything in the form is outside text: what is kept is capped, and
//! none of it, nor any answer, is logged or named in an error.

use std::fmt;

use serde_json::{Map, Value};
use skein_proto::structured::{QuestionItem, QuestionOption, QuestionReply};

use crate::acp::ElicitationRequest;

/// Most questions in one form; a form with more is refused.
const MAX_QUESTIONS: usize = 16;
/// Most options of one question; a form with more is refused.
const MAX_OPTIONS: usize = 32;
/// Bytes kept of a question, an option's description or its preview.
const MAX_TEXT_BYTES: usize = 4096;
/// Bytes kept of a question's header.
const MAX_HEADER_BYTES: usize = 256;
/// Longest option label. A longer one refuses the form: the answer must equal
/// the adapter's `const`, so a label is never cut.
const MAX_LABEL_BYTES: usize = 512;
/// Longest typed answer taken; a longer one is refused, not cut.
const MAX_ANSWER_BYTES: usize = 16 * 1024;

/// Why a set of answers does not fit its questions. Questions count from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InvalidAnswer {
    WrongCount { expected: usize, got: usize },
    UnknownOption { question: usize },
    DuplicateOption { question: usize },
    SingleChoice { question: usize },
    TextTooLong { question: usize },
}

impl fmt::Display for InvalidAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongCount { expected, got } => {
                write!(f, "Expected {expected} answers but got {got}.")
            }
            Self::UnknownOption { question } => write!(
                f,
                "Question {question} has a selection that is not one of its options."
            ),
            Self::DuplicateOption { question } => {
                write!(f, "Question {question} has the same option selected twice.")
            }
            Self::SingleChoice { question } => {
                write!(f, "Question {question} takes only one option.")
            }
            Self::TextTooLong { question } => write!(
                f,
                "The typed answer to question {question} is longer than {MAX_ANSWER_BYTES} bytes."
            ),
        }
    }
}

impl std::error::Error for InvalidAnswer {}

/// The questions `req` asks, or `None` if it is not an `AskUserQuestion` form.
/// Only that tool's form carries a `toolCallId`; property names alone do not
/// make a form a question. A form over the limits on questions, options or
/// label length is refused whole.
pub(crate) fn questions_from_form(req: &ElicitationRequest) -> Option<Vec<QuestionItem>> {
    if req.tool_call_id.is_none() || req.mode != "form" {
        return None;
    }
    let properties = req.requested_schema.get("properties")?.as_object()?;
    let mut questions = Vec::new();
    while let Some(property) = properties.get(&question_key(questions.len())) {
        if questions.len() == MAX_QUESTIONS {
            return None;
        }
        questions.push(question(property.as_object()?, &req.message)?);
    }
    (!questions.is_empty()).then_some(questions)
}

/// The content of an accepted form: `answers[N]` answers `questions[N]`. A
/// question with nothing selected or typed gets no key, which the adapter
/// reads as unanswered.
pub(crate) fn form_content(
    questions: &[QuestionItem],
    answers: &[QuestionReply],
) -> Result<Value, InvalidAnswer> {
    if answers.len() != questions.len() {
        return Err(InvalidAnswer::WrongCount {
            expected: questions.len(),
            got: answers.len(),
        });
    }
    let mut content = Map::new();
    for (index, (asked, reply)) in questions.iter().zip(answers).enumerate() {
        let number = index + 1;
        check_selected(asked, &reply.selected, number)?;
        if let Some(first) = reply.selected.first() {
            let value = if asked.multi_select {
                Value::from(reply.selected.clone())
            } else {
                Value::from(first.as_str())
            };
            content.insert(question_key(index), value);
        }
        if let Some(text) = reply.text.as_deref().filter(|t| !t.trim().is_empty()) {
            if text.len() > MAX_ANSWER_BYTES {
                return Err(InvalidAnswer::TextTooLong { question: number });
            }
            content.insert(format!("{}_custom", question_key(index)), text.into());
        }
    }
    Ok(Value::Object(content))
}

fn question_key(index: usize) -> String {
    format!("question_{index}")
}

fn check_selected(
    asked: &QuestionItem,
    selected: &[String],
    question: usize,
) -> Result<(), InvalidAnswer> {
    if !asked.multi_select && selected.len() > 1 {
        return Err(InvalidAnswer::SingleChoice { question });
    }
    for (at, label) in selected.iter().enumerate() {
        if !asked.options.iter().any(|option| option.label == *label) {
            return Err(InvalidAnswer::UnknownOption { question });
        }
        if selected[..at].contains(label) {
            return Err(InvalidAnswer::DuplicateOption { question });
        }
    }
    Ok(())
}

/// One `question_N` property. `message` is the question's text when the
/// property has none, as the adapter sends a lone question.
fn question(property: &Map<String, Value>, message: &str) -> Option<QuestionItem> {
    let multi_select = property.get("type").and_then(Value::as_str) == Some("array");
    let choices = if multi_select {
        property.get("items").and_then(|items| items.get("anyOf"))
    } else {
        property.get("oneOf")
    };
    let options: Vec<QuestionOption> = choices
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(option)
        .collect();
    if options.len() > MAX_OPTIONS || options.iter().any(|o| o.label.len() > MAX_LABEL_BYTES) {
        return None;
    }
    Some(QuestionItem {
        header: text_of(property.get("title"), MAX_HEADER_BYTES),
        question: text_of(property.get("description"), MAX_TEXT_BYTES)
            .unwrap_or_else(|| capped(message, MAX_TEXT_BYTES)),
        multi_select,
        options,
    })
}

fn option(choice: &Value) -> Option<QuestionOption> {
    let label = choice.get("const")?.as_str()?;
    let preview = choice
        .get("_meta")
        .and_then(|meta| meta.get("_claude/askUserQuestionOption"))
        .and_then(|meta| meta.get("preview"));
    Some(QuestionOption {
        label: label.to_owned(),
        description: text_of(choice.get("description"), MAX_TEXT_BYTES),
        preview: text_of(preview, MAX_TEXT_BYTES),
    })
}

/// A non-empty string value, capped.
fn text_of(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(|text| capped(text, max))
}

/// The longest prefix of `text` within `max` bytes that ends on a char.
pub(crate) fn capped(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
#[path = "question_form_tests.rs"]
mod tests;
