use serde_json::{Value, json};
use skein_proto::structured::{QuestionItem, QuestionOption, QuestionReply};

use super::{
    InvalidAnswer, MAX_ANSWER_BYTES, MAX_HEADER_BYTES, MAX_LABEL_BYTES, MAX_OPTIONS, MAX_QUESTIONS,
    MAX_TEXT_BYTES, form_content, questions_from_form,
};
use crate::acp::ElicitationRequest;

fn request(params: Value) -> ElicitationRequest {
    serde_json::from_value(params).unwrap()
}

fn form(message: &str, properties: &Value) -> ElicitationRequest {
    request(json!({
        "mode": "form",
        "sessionId": "s",
        "toolCallId": "toolu_1",
        "message": message,
        "requestedSchema": {"type": "object", "properties": properties},
    }))
}

fn option(label: &str, description: Option<&str>, preview: Option<&str>) -> QuestionOption {
    QuestionOption {
        label: label.into(),
        description: description.map(Into::into),
        preview: preview.map(Into::into),
    }
}

fn item(multi_select: bool, labels: &[&str]) -> QuestionItem {
    QuestionItem {
        header: None,
        question: "q".into(),
        multi_select,
        options: labels.iter().map(|l| option(l, None, None)).collect(),
    }
}

fn reply(selected: &[&str], text: Option<&str>) -> QuestionReply {
    QuestionReply {
        selected: selected.iter().map(|&s| s.to_owned()).collect(),
        text: text.map(Into::into),
    }
}

fn custom() -> Value {
    json!({"type": "string", "title": "Other", "description": "Type your own answer"})
}

// ---- form to questions ----

#[test]
fn single_choice_takes_the_message_as_its_text() {
    let req = form(
        "Which DB?",
        &json!({
            "question_0": {"type": "string", "title": "Database", "oneOf": [
                {"const": "Postgres", "title": "Postgres", "description": "Relational"},
                {"const": "Redis", "title": "Redis"},
            ]},
            "question_0_custom": custom(),
        }),
    );
    assert_eq!(
        questions_from_form(&req),
        Some(vec![QuestionItem {
            header: Some("Database".into()),
            question: "Which DB?".into(),
            multi_select: false,
            options: vec![
                option("Postgres", Some("Relational"), None),
                option("Redis", None, None),
            ],
        }])
    );
}

#[test]
fn multi_select_reads_items_any_of() {
    let req = form(
        "Which DBs?",
        &json!({"question_0": {"type": "array", "title": "Database",
            "items": {"anyOf": [{"const": "Postgres", "title": "Postgres"}]}}}),
    );
    let got = questions_from_form(&req).unwrap();
    assert!(got[0].multi_select);
    assert_eq!(got[0].options, vec![option("Postgres", None, None)]);
}

#[test]
fn several_questions_follow_their_index_not_the_map_order() {
    let req = form(
        "Please answer the following questions.",
        &json!({
            "question_2": {"type": "string", "description": "Third?"},
            "question_1_custom": custom(),
            "question_1": {"type": "string", "description": "Second?"},
            "question_0": {"type": "string", "description": "First?"},
            "question_4": {"type": "string", "description": "After a gap"},
        }),
    );
    let asked: Vec<_> = questions_from_form(&req)
        .unwrap()
        .into_iter()
        .map(|q| q.question)
        .collect();
    assert_eq!(asked, ["First?", "Second?", "Third?"]);
}

#[test]
fn option_previews_come_from_meta() {
    let req = form(
        "Which?",
        &json!({"question_0": {"type": "string", "oneOf": [
            {"const": "A", "_meta": {"_claude/askUserQuestionOption": {"preview": "<a>"}}},
            {"const": "B", "_meta": {"_claude/askUserQuestionOption": {"preview": 3}}},
        ]}}),
    );
    assert_eq!(
        questions_from_form(&req).unwrap()[0].options,
        vec![option("A", None, Some("<a>")), option("B", None, None)]
    );
}

#[test]
fn missing_parts_are_left_out() {
    let cases = [
        json!({"type": "string"}),
        json!({"type": "string", "title": "", "description": "", "oneOf": []}),
        json!({"type": "string", "title": 7, "oneOf": [{"title": "x"}, {"const": 1}, "y"]}),
    ];
    for property in cases {
        let req = form("Why?", &json!({"question_0": property}));
        assert_eq!(
            questions_from_form(&req),
            Some(vec![QuestionItem {
                header: None,
                question: "Why?".into(),
                multi_select: false,
                options: vec![],
            }]),
            "{property}"
        );
    }
}

#[test]
fn other_forms_are_not_questions() {
    let ok = json!({"type": "string"});
    let base = json!({
        "mode": "form", "toolCallId": "t", "message": "m",
        "requestedSchema": {"type": "object", "properties": {"question_0": ok}},
    });
    assert!(questions_from_form(&request(base.clone())).is_some());

    let mut no_tool_call = base.clone();
    no_tool_call.as_object_mut().unwrap().remove("toolCallId");
    let mut url = base.clone();
    url["mode"] = "url".into();
    let mut no_schema = base.clone();
    no_schema.as_object_mut().unwrap().remove("requestedSchema");
    for params in [no_tool_call, url, no_schema] {
        assert_eq!(
            questions_from_form(&request(params.clone())),
            None,
            "{params}"
        );
    }

    for properties in [
        json!({}),
        json!({"name": {"type": "string"}}),
        json!({"question_1": ok}),
        json!({"question_0": "text"}),
        json!({"question_0": ok, "question_1": null}),
        json!({"question_0": ok, "question_1": []}),
    ] {
        let req = form("m", &properties);
        assert_eq!(questions_from_form(&req), None, "{properties}");
    }
}

fn counted(questions: usize, options: usize) -> Option<Vec<QuestionItem>> {
    let options: Vec<_> = (0..options)
        .map(|i| json!({"const": i.to_string()}))
        .collect();
    let properties: serde_json::Map<_, _> = (0..questions)
        .map(|i| {
            let property = json!({"type": "string", "oneOf": options});
            (format!("question_{i}"), property)
        })
        .collect();
    questions_from_form(&form("m", &Value::Object(properties)))
}

#[test]
fn a_form_over_the_counts_is_refused_whole() {
    let got = counted(MAX_QUESTIONS, MAX_OPTIONS).unwrap();
    assert_eq!(got.len(), MAX_QUESTIONS);
    assert_eq!(got[0].options.len(), MAX_OPTIONS);
    assert_eq!(counted(MAX_QUESTIONS + 1, 1), None);
    assert_eq!(counted(1, MAX_OPTIONS + 1), None);
}

#[test]
fn a_label_is_never_cut() {
    let asked = |label: String| {
        questions_from_form(&form(
            "m",
            &json!({"question_0": {"type": "string", "oneOf": [{"const": label}]}}),
        ))
    };
    let longest = "x".repeat(MAX_LABEL_BYTES);
    assert_eq!(asked(longest.clone()).unwrap()[0].options[0].label, longest);
    assert_eq!(asked("x".repeat(MAX_LABEL_BYTES + 1)), None);
}

#[test]
fn long_strings_are_cut_on_a_char_boundary() {
    // Two bytes a char after one of one byte, so every even cap splits a char.
    let long = format!("a{}", "ö".repeat(MAX_TEXT_BYTES));
    let req = form(
        &long,
        &json!({
            "question_0": {"type": "string", "title": long, "oneOf": [{
                "const": "A", "description": long,
                "_meta": {"_claude/askUserQuestionOption": {"preview": long}},
            }]},
            "question_1": {"type": "string", "description": long},
        }),
    );
    let got = questions_from_form(&req).unwrap();
    let option = &got[0].options[0];
    for (text, max) in [
        (got[0].header.as_ref().unwrap(), MAX_HEADER_BYTES),
        (&got[0].question, MAX_TEXT_BYTES),
        (&got[1].question, MAX_TEXT_BYTES),
        (option.description.as_ref().unwrap(), MAX_TEXT_BYTES),
        (option.preview.as_ref().unwrap(), MAX_TEXT_BYTES),
    ] {
        assert_eq!(text.len(), max - 1);
        assert!(long.starts_with(text.as_str()));
    }
}

// ---- answers to content ----

#[test]
fn content_for_each_kind_of_answer() {
    let single = || item(false, &["Postgres", "Redis"]);
    let multi = || item(true, &["Postgres", "Redis"]);
    let cases = [
        (
            single(),
            reply(&["Postgres"], None),
            json!({"question_0": "Postgres"}),
        ),
        (
            multi(),
            reply(&["Redis", "Postgres"], None),
            json!({"question_0": ["Redis", "Postgres"]}),
        ),
        (
            multi(),
            reply(&["Redis"], None),
            json!({"question_0": ["Redis"]}),
        ),
        (
            single(),
            reply(&[], Some("  SQLite\n")),
            json!({"question_0_custom": "  SQLite\n"}),
        ),
        (
            single(),
            reply(&["Redis"], Some("cache only")),
            json!({"question_0": "Redis", "question_0_custom": "cache only"}),
        ),
        (
            multi(),
            reply(&["Postgres", "Redis"], Some("SQLite")),
            json!({"question_0": ["Postgres", "Redis"], "question_0_custom": "SQLite"}),
        ),
        (
            item(false, &[]),
            reply(&[], Some("typed")),
            json!({"question_0_custom": "typed"}),
        ),
        (single(), reply(&[], None), json!({})),
        (multi(), reply(&[], Some(" \t\n")), json!({})),
    ];
    for (asked, answer, expected) in cases {
        assert_eq!(
            form_content(&[asked], std::slice::from_ref(&answer)),
            Ok(expected),
            "{answer:?}"
        );
    }
}

#[test]
fn several_answers_share_one_object() {
    let questions = [item(false, &["A"]), item(true, &["B"]), item(false, &["C"])];
    let answers = [reply(&["A"], None), reply(&[], None), reply(&[], Some("d"))];
    assert_eq!(
        form_content(&questions, &answers),
        Ok(json!({"question_0": "A", "question_2_custom": "d"}))
    );
    let none = [reply(&[], None), reply(&[], None), reply(&[], None)];
    assert_eq!(form_content(&questions, &none), Ok(json!({})));
}

#[test]
fn answers_that_do_not_fit_are_refused() {
    let questions = [item(false, &["A", "B"]), item(true, &["C", "D"])];
    let blank = || reply(&[], None);
    let too_long = "x".repeat(MAX_ANSWER_BYTES + 1);
    let cases = [
        (
            vec![blank()],
            InvalidAnswer::WrongCount {
                expected: 2,
                got: 1,
            },
        ),
        (
            vec![blank(), blank(), blank()],
            InvalidAnswer::WrongCount {
                expected: 2,
                got: 3,
            },
        ),
        (
            vec![reply(&["C"], None), blank()],
            InvalidAnswer::UnknownOption { question: 1 },
        ),
        (
            vec![blank(), reply(&["C", "c"], None)],
            InvalidAnswer::UnknownOption { question: 2 },
        ),
        (
            vec![blank(), reply(&["C", "C"], None)],
            InvalidAnswer::DuplicateOption { question: 2 },
        ),
        (
            vec![reply(&["A", "B"], None), blank()],
            InvalidAnswer::SingleChoice { question: 1 },
        ),
        (
            vec![blank(), reply(&[], Some(&too_long))],
            InvalidAnswer::TextTooLong { question: 2 },
        ),
    ];
    for (answers, expected) in cases {
        assert_eq!(form_content(&questions, &answers), Err(expected));
        assert!(expected.to_string().ends_with('.'));
    }
}

#[test]
fn a_typed_answer_at_the_cap_is_taken() {
    let text = "x".repeat(MAX_ANSWER_BYTES);
    let got = form_content(&[item(false, &[])], &[reply(&[], Some(&text))]).unwrap();
    assert_eq!(got["question_0_custom"], Value::from(text));
}

#[test]
fn content_keys_are_the_schema_property_names() {
    let req = form(
        "Please answer the following questions.",
        &json!({
            "question_0": {"type": "string", "oneOf": [{"const": "A"}]},
            "question_0_custom": custom(),
            "question_1": {"type": "array", "items": {"anyOf": [{"const": "B"}]}},
            "question_1_custom": custom(),
        }),
    );
    let questions = questions_from_form(&req).unwrap();
    let answers = [reply(&["A"], Some("a")), reply(&["B"], Some("b"))];
    let content = form_content(&questions, &answers).unwrap();
    let mut keys: Vec<_> = content.as_object().unwrap().keys().collect();
    let mut names: Vec<_> = req.requested_schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    keys.sort();
    names.sort();
    assert_eq!(keys, names);
}
