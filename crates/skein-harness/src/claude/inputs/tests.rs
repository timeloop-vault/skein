use std::io::{Read, Write};

use serde_json::json;

use super::super::prompt::user_prompt_text;
use super::*;

fn file(lines: &[&[u8]]) -> tempfile::NamedTempFile {
    let mut f = tempfile::NamedTempFile::new().unwrap();
    f.write_all(&lines.join(&b'\n')).unwrap();
    f
}

fn read_rows(rows: &[Value]) -> SessionInputs {
    let lines: Vec<String> = rows.iter().map(Value::to_string).collect();
    let bytes: Vec<&[u8]> = lines.iter().map(String::as_bytes).collect();
    inputs(file(&bytes).path()).unwrap()
}

fn kinds(rows: &[Value]) -> Vec<InputKind> {
    read_rows(rows).items.into_iter().map(|i| i.kind).collect()
}

fn prompt_row(uuid: &str, text: &str) -> Value {
    json!({"type": "user", "uuid": uuid, "message": {"content": text}})
}

fn queued_row(source: &str, prompt: &Value) -> Value {
    json!({"type": "attachment", "attachment": {
        "type": "queued_command", "commandMode": "prompt",
        "origin": {"kind": "human"}, "source_uuid": source, "prompt": prompt,
    }})
}

fn queued(source: &str, text: &str, images: usize) -> InputKind {
    InputKind::QueuedPrompt {
        text: text.into(),
        source_uuid: Some(source.into()),
        images,
    }
}

fn use_row(id: &str, name: &str, input: &Value) -> Value {
    json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": id, "name": name, "input": input},
    ]}})
}

fn result_row(id: &str, content: &Value) -> Value {
    json!({"type": "user", "toolUseResult": "ok", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": content},
    ]}})
}

#[test]
fn a_long_prompt_is_not_cut() {
    let text = "ö".repeat(500);
    let row = json!({"type": "user", "promptSource": "typed", "origin": {"kind": "human"},
        "message": {"content": [{"type": "text", "text": text}, {"type": "image"}]}});

    assert_eq!(
        kinds(std::slice::from_ref(&row)),
        [InputKind::Prompt {
            text,
            origin_kind: Some("human".into()),
            prompt_source: Some("typed".into()),
            images: 1,
        }]
    );
    assert_eq!(user_prompt_text(&row).unwrap().chars().count(), 201);
}

#[test]
fn queued_prompts_as_string_and_blocks() {
    let blocks = json!([{"type": "text", "text": "one"}, {"type": "image"},
        {"type": "text", "text": "two"}]);
    let got = kinds(&[
        queued_row("q1", &json!("also this")),
        queued_row("q2", &blocks),
        queued_row("q3", &json!("  ")),
    ]);

    assert_eq!(
        got,
        [queued("q1", "also this", 0), queued("q2", "one\ntwo", 1)]
    );
}

#[test]
fn a_queued_duplicate_is_dropped_by_id_in_either_order() {
    let q = queued_row("u1", &json!("same words"));
    let p = prompt_row("u1", "same words");
    for rows in [[q.clone(), p.clone()], [p.clone(), q.clone()]] {
        let got = kinds(&rows);
        assert_eq!(got.len(), 1);
        assert!(matches!(got[0], InputKind::Prompt { .. }));
    }

    let other = queued_row("u2", &json!("same words"));
    assert_eq!(kinds(&[p, other])[1], queued("u2", "same words", 0));
}

#[test]
fn question_answers_with_notes_lists_and_gaps() {
    let answer = |annotations: Option<Value>| {
        let mut result = json!({
            "questions": [
                {"question": "Which colour?", "header": "Colour"},
                {"question": "Which sizes?"},
                {"question": "Anything else?"},
            ],
            "answers": {"Which colour?": "red, dark", "Which sizes?": ["S", "M"]},
        });
        if let Some(a) = annotations {
            result["annotations"] = a;
        }
        let mut row = result_row("t1", &json!("User has answered"));
        row["toolUseResult"] = result;
        kinds(&[use_row("t1", "AskUserQuestion", &json!({})), row])
    };
    let question = |question: &str, header: Option<&str>, answers: &[&str], notes: Option<&str>| {
        AnsweredQuestion {
            question: question.into(),
            header: header.map(Into::into),
            answers: answers.iter().map(|&a| a.into()).collect(),
            notes: notes.map(Into::into),
            preview: None,
        }
    };
    let expected = |notes| {
        [InputKind::QuestionAnswer {
            tool_use_id: Some("t1".into()),
            questions: vec![
                question("Which colour?", Some("Colour"), &["red, dark"], notes),
                question("Which sizes?", None, &["S", "M"], None),
                question("Anything else?", None, &[], None),
            ],
            response: None,
        }]
    };

    let notes = json!({"Which colour?": {"notes": "not too dark"}});
    assert_eq!(answer(Some(notes)), expected(Some("not too dark")));
    assert_eq!(answer(None), expected(None));
}

#[test]
fn tool_results_are_joined_flagged_and_uncut() {
    let name = "mcp__plugin_skein_api__read_messages";
    let mail = "m".repeat(400);
    let mut failed = result_row("gone", &json!("boom"));
    failed["message"]["content"][0]["is_error"] = json!(true);
    let got = kinds(&[
        use_row("t1", name, &json!({"include_read": true})),
        result_row(
            "t1",
            &json!([{"type": "text", "text": mail}, {"type": "image"},
                {"type": "tool_reference"}, {"type": "text", "text": "end"}]),
        ),
        result_row(
            "t1",
            &json!("\n<persisted-output>\nsaved to /w/proj/out.txt"),
        ),
        result_row("t1", &json!("grep found <persisted-output> in /w/proj")),
        failed,
    ]);

    let joined = |text: String, persisted| InputKind::ToolResult {
        tool_use_id: "t1".into(),
        name: Some(name.into()),
        input: json!({"include_read": true}),
        text,
        is_error: false,
        persisted,
    };
    assert_eq!(got[0], joined(format!("{mail}\nend"), false));
    assert_eq!(
        got[1],
        joined(
            "\n<persisted-output>\nsaved to /w/proj/out.txt".into(),
            true
        )
    );
    assert_eq!(
        got[2],
        joined("grep found <persisted-output> in /w/proj".into(), false)
    );
    assert_eq!(
        got[3],
        InputKind::ToolResult {
            tool_use_id: "gone".into(),
            name: None,
            input: Value::Null,
            text: "boom".into(),
            is_error: true,
            persisted: false,
        }
    );
}

#[test]
fn a_declined_question_stays_a_tool_result() {
    let mut row = result_row("t1", &json!("declined"));
    row["toolUseResult"] = json!("User declined to answer");

    assert!(matches!(kinds(&[row])[..], [InputKind::ToolResult { .. }]));
}

#[test]
fn compaction_is_marked_without_its_summary() {
    let got = read_rows(&[
        json!({"type": "system", "subtype": "compact_boundary", "content": "compacted"}),
        json!({"type": "user", "isCompactSummary": true, "isMeta": true,
            "message": {"content": "summary of the earlier asks"}}),
    ]);

    assert_eq!(got.items.len(), 2);
    assert!(got.items.iter().all(|i| i.kind == InputKind::Compaction));
}

#[test]
fn excluded_rows_yield_nothing() {
    let with = |mut row: Value, key: &str, value: Value| {
        row[key] = value;
        row
    };
    let prompt = || prompt_row("u", "hidden");
    let result = || result_row("t", &json!("hidden"));
    let queue = || queued_row("q", &json!("hidden"));
    let queue_with = |key: &str, value: Value| {
        let mut row = queue();
        row["attachment"][key] = value;
        row
    };
    let boundary = json!({"type": "system", "subtype": "compact_boundary"});

    let got = read_rows(&[
        with(prompt(), "isSidechain", json!(true)),
        with(prompt(), "isMeta", json!(true)),
        with(prompt(), "queueTranscriptOnly", json!(true)),
        with(prompt(), "origin", json!({"kind": "peer"})),
        with(prompt(), "origin", json!({"kind": "task-notification"})),
        prompt_row("u", "<task-notification>done</task-notification>"),
        prompt_row("u", "<local-command-stdout>hidden</local-command-stdout>"),
        with(queue(), "queueTranscriptOnly", json!(true)),
        with(result(), "isSidechain", json!(true)),
        with(result(), "isMeta", json!(true)),
        with(queue(), "isSidechain", json!(true)),
        with(queue(), "isMeta", json!(true)),
        queue_with("isMeta", json!(true)),
        queue_with("origin", json!({"kind": "task-notification"})),
        queue_with("commandMode", json!("task-notification")),
        queue_with("type", json!("other")),
        with(boundary, "isSidechain", json!(true)),
        json!({"type": "something-new", "message": {"content": "hidden"}}),
        json!({"no": "type"}),
    ]);

    assert_eq!(got, SessionInputs::default());
    assert!(got.is_complete());
}

#[test]
fn bad_lines_are_counted_and_the_rest_returned() {
    let first = prompt_row("u1", "first").to_string();
    let second = prompt_row("u2", "second").to_string();
    let f = file(&[
        first.as_bytes(),
        b"not json",
        b"",
        b"  \r",
        b"{\"type\":\"\xff\"}",
        b"[1, 2]",
        second.as_bytes(),
        b"{\"type\":\"user\",\"mess",
    ]);

    let got = inputs(f.path()).unwrap();

    assert_eq!(got.unparsed_lines, 4);
    assert!(!got.is_complete());
    assert_eq!(got.items.len(), 2);
}

#[test]
fn items_keep_file_order_and_row_fields() {
    let mut first = prompt_row("u1", "first");
    first["timestamp"] = json!("1970-01-01T00:00:01.500Z");
    first["cwd"] = json!("/w/proj");

    let got = read_rows(&[
        first,
        queued_row("q", &json!("second")),
        prompt_row("u3", "third"),
    ]);

    let fields: Vec<_> = got
        .items
        .iter()
        .map(|i| (i.uuid.as_deref(), i.timestamp_ms, i.cwd.as_deref()))
        .collect();
    assert_eq!(
        fields,
        [
            (Some("u1"), Some(1500), Some("/w/proj")),
            (None, None, None),
            (Some("u3"), None, None),
        ]
    );
}

#[test]
fn a_missing_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(inputs(&dir.path().join("none.jsonl")).is_err());
}

#[test]
fn a_read_error_part_way_is_an_error() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("disk gone"))
        }
    }
    let line = format!("{}\n", prompt_row("u1", "kept?"));

    assert!(read(BufReader::new(line.as_bytes().chain(Broken))).is_err());
}

fn prompt(text: &str, images: usize) -> InputKind {
    InputKind::Prompt {
        text: text.into(),
        origin_kind: None,
        prompt_source: None,
        images,
    }
}

#[test]
fn slash_commands_in_both_tag_orders() {
    let command = |name: &str, args: &str| InputKind::Command {
        name: name.into(),
        args: args.into(),
        images: 0,
    };
    let mut human = prompt_row(
        "u3",
        "<command-message>loop</command-message>\n<command-name>/loop</command-name>\n\
         <command-args>end with </command-args> like that</command-args>",
    );
    human["origin"] = json!({"kind": "human"});
    let got = kinds(&[
        prompt_row(
            "u1",
            "<command-name>/skill</command-name>\n<command-message>skill</command-message>\n\
             <command-args>\n do this\nand that \n</command-args>",
        ),
        prompt_row(
            "u2",
            "  <command-message>model</command-message>\n<command-name>/model</command-name>",
        ),
        human,
    ]);

    assert_eq!(
        got,
        [
            command("/skill", "do this\nand that"),
            command("/model", ""),
            command("/loop", "end with </command-args> like that"),
        ]
    );
}

#[test]
fn rows_that_are_not_slash_commands() {
    let text = "<command-name>/model</command-name>";
    let with = |key: &str, value: Value| {
        let mut row = prompt_row("u", text);
        row[key] = value;
        row
    };
    let mut result = result_row("t", &json!("ok"));
    result["message"]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "text", "text": text}));

    let got = kinds(&[
        with("isMeta", json!(true)),
        with("isSidechain", json!(true)),
        with("queueTranscriptOnly", json!(true)),
        with("toolUseResult", json!("ok")),
        with("origin", json!({"kind": "peer"})),
        with("origin", json!({"kind": "other"})),
        prompt_row("u", "<command-message>no name</command-message>"),
    ]);
    assert_eq!(got, []);
    assert!(matches!(
        kinds(&[result])[..],
        [InputKind::ToolResult { .. }]
    ));
    assert_eq!(
        kinds(&[with("isCompactSummary", json!(true))]),
        [InputKind::Compaction]
    );
    let quoted = "run <command-name>/model</command-name>";
    assert_eq!(kinds(&[prompt_row("u", quoted)]), [prompt(quoted, 0)]);
}

#[test]
fn image_only_prompts_are_kept() {
    let image = || json!([{"type": "image"}, {"type": "text", "text": " "}]);
    let row = |content: Value| json!({"type": "user", "message": {"content": content}});
    let mut peer = row(image());
    peer["origin"] = json!({"kind": "other"});

    let got = kinds(&[
        row(image()),
        queued_row("q", &image()),
        peer,
        row(json!([])),
        row(json!("  ")),
        queued_row("q2", &json!([{"type": "text", "text": " "}])),
    ]);

    assert_eq!(got, [prompt("", 1), queued("q", "", 1)]);
}

#[test]
fn interrupt_markers_are_left_out_but_quotes_stay() {
    let quote = "why did I see [Request interrupted by user]?";
    let got = kinds(&[
        prompt_row("u1", "[Request interrupted by user]"),
        prompt_row("u2", " [Request interrupted by user for tool use]\n"),
        prompt_row("u3", quote),
    ]);

    assert_eq!(got, [prompt(quote, 0)]);
}

#[test]
fn the_oversized_mcp_pointer_is_persisted() {
    let persisted = |text: &str| match kinds(&[result_row("t", &json!(text))]).remove(0) {
        InputKind::ToolResult { persisted, .. } => persisted,
        other => panic!("{other:?}"),
    };
    let tail = "exceeds maximum allowed tokens. Output has been saved to /w/proj/out.txt";

    assert!(persisted(&format!(
        "Error: result (90000 characters) {tail}"
    )));
    assert!(persisted(&format!(
        "Error: result (90000 characters across 12 lines) {tail}\nRead it in parts."
    )));
    assert!(!persisted(&format!("Error: result (1 characters)\n{tail}")));
    assert!(!persisted(&format!(
        "the log says Error: result (2) {tail}"
    )));
    assert!(!persisted(
        "Error: result (3 characters) exceeds maximum allowed tokens."
    ));
}

#[test]
fn a_questions_array_from_another_tool_is_a_tool_result() {
    let row = |id: &str| {
        let mut row = result_row(id, &json!("ok"));
        row["toolUseResult"] = json!({"questions": [{"question": "Why?"}]});
        row
    };

    let other = kinds(&[use_row("t1", "mcp__quiz__list", &json!({})), row("t1")]);
    assert!(matches!(other[..], [InputKind::ToolResult { .. }]));
    let unjoined = kinds(&[row("t2")]);
    assert!(matches!(unjoined[..], [InputKind::QuestionAnswer { .. }]));
}

#[test]
fn a_typed_response_instead_of_an_option() {
    let mut row = result_row("t1", &json!("ok"));
    row["toolUseResult"] = json!({
        "questions": [{"question": "Which one?"}],
        "answers": {},
        "response": "neither, use /w/proj",
    });

    let got = kinds(&[row]).remove(0);

    let InputKind::QuestionAnswer {
        questions,
        response,
        ..
    } = got
    else {
        panic!("{got:?}");
    };
    assert_eq!(questions[0].answers, [] as [String; 0]);
    assert_eq!(response.as_deref(), Some("neither, use /w/proj"));
}

#[test]
fn a_prompt_starting_with_a_quoted_tag_stays_whole() {
    let text = "<command-name>/model</command-name> is what I mean, why?";
    let mut row = prompt_row("u", text);
    row["origin"] = json!({"kind": "human"});

    assert_eq!(
        kinds(&[row]),
        [InputKind::Prompt {
            text: text.into(),
            origin_kind: Some("human".into()),
            prompt_source: None,
            images: 0,
        }]
    );
}

#[test]
fn human_images_with_a_command_or_alone() {
    let row = |content: Value| json!({"type": "user", "origin": {"kind": "human"}, "message": {"content": content}});
    let command = "<command-name>/skill</command-name><command-args>see</command-args>";

    let got = kinds(&[
        row(json!([{"type": "image"}, {"type": "text", "text": command}])),
        row(json!([{"type": "image"}])),
    ]);

    assert_eq!(
        got,
        [
            InputKind::Command {
                name: "/skill".into(),
                args: "see".into(),
                images: 1,
            },
            InputKind::Prompt {
                text: String::new(),
                origin_kind: Some("human".into()),
                prompt_source: None,
                images: 1,
            },
        ]
    );
}

#[test]
fn a_no_origin_prompt_starting_with_a_tag_is_returned() {
    for text in [
        "<div class=\"a\">\n  <p>hi</p>\n</div>\nmake this blue",
        "<div>only markup</div>",
        "<system-reminder>x</system-reminder> why do I see this?",
        "<bash-inputs>x</bash-inputs>",
        "<bash-stdout>a</bash-stdout>\nwhy?\n<bash-stderr>b</bash-stderr>",
    ] {
        assert_eq!(kinds(&[prompt_row("u", text)]), [prompt(text, 0)]);
        assert_eq!(user_prompt_text(&prompt_row("u", text)), None);
    }
}

#[test]
fn harness_rows_without_origin_stay_excluded() {
    for text in [
        "<local-command-stdout>done</local-command-stdout>",
        "<bash-input>ls</bash-input>",
        "<bash-stdout>out</bash-stdout><bash-stderr></bash-stderr>",
        "\n<teammate-message teammate_id=\"a\">\nhi\n</teammate-message>\n",
        "<command-message>x</command-message>\n<command-name>x</command-name>\n\
         <skill-format>true</skill-format>",
    ] {
        assert_eq!(kinds(&[prompt_row("u", text)]), [], "{text}");
    }
}

#[test]
fn the_preview_of_the_picked_option_is_carried() {
    let preview = |annotation: Value| {
        let mut row = result_row("t1", &json!("ok"));
        row["toolUseResult"] = json!({
            "questions": [{"question": "Which one?"}],
            "answers": {"Which one?": "A"},
            "annotations": {"Which one?": annotation},
        });
        match kinds(&[row]).remove(0) {
            InputKind::QuestionAnswer { mut questions, .. } => questions.remove(0).preview,
            other => panic!("{other:?}"),
        }
    };

    assert_eq!(
        preview(json!({"preview": "fn a() {}"})).as_deref(),
        Some("fn a() {}")
    );
    assert_eq!(preview(json!({"notes": "n"})), None);
}

#[test]
fn an_answer_without_a_preview_field_still_deserializes() {
    let old = json!({"question": "Why?", "header": null, "answers": [], "notes": null});

    let got: AnsweredQuestion = serde_json::from_value(old).unwrap();

    assert_eq!(got.preview, None);
}
