//! A real shell PTY behind the real socket server, driven by the real
//! client (#796): attach, typing, resizing, binary output, detaching and a
//! client that goes away. Raw mode; frames mode is in `e2e_frames`.

use serde_json::{Value, json};
use skein_proto::wire::StreamItem;

use super::support_e2e::{
    Attached, E2e, HARNESS, detach, echo_pair, ensure, ordered, pty_resize, pty_write, unique,
    until,
};
use crate::pty::TerminalMode;

fn raw() -> E2e {
    E2e::start(TerminalMode::Raw, true)
}

/// `s` cut into `n` consecutive pieces (ASCII input).
fn split_into(s: &str, n: usize) -> Vec<&str> {
    (0..n)
        .map(|i| &s[i * s.len() / n..(i + 1) * s.len() / n])
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn attaching_returns_the_spawn_result_and_the_shells_output_arrives_as_bytes() {
    let e = raw();
    let client = e.client().await;
    let mut a = Attached::open(&client, 24, 80).await;
    assert_eq!(a.reply["started"], json!(true));
    assert_eq!(a.reply["exited"], json!(false));
    assert!(a.attach_id >= 1);
    assert!(e.d.pty.is_alive(&a.pty_id));

    // Output the daemon side caused (no input over the socket yet).
    let (typed, printed) = echo_pair("attach");
    e.d.pty.write(&a.pty_id, typed.as_bytes()).unwrap();
    a.wait_text(&printed).await;
    assert!(a.data_items >= 1);
    assert!(a.grids.is_empty(), "raw mode sends no grid");
    assert!(!a.text().contains("\"chunk\""), "output is not JSON");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_over_the_ordered_path_reaches_the_shell_and_its_output_comes_back() {
    let e = raw();
    let client = e.client().await;
    let mut a = Attached::open(&client, 24, 80).await;
    let (typed, printed) = echo_pair("typed");
    a.type_in(&client, &typed).await;
    a.wait_text(&printed).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn twenty_back_to_back_writes_type_one_command_in_order() {
    let e = raw();
    let client = e.client().await;
    let mut a = Attached::open(&client, 24, 80).await;
    let (typed, printed) = echo_pair("order");

    // All twenty are queued before any answer is read.
    let pending: Vec<_> = split_into(&typed, 20)
        .into_iter()
        .map(|piece| client.request_ordered(pty_write(&a.pty_id, Some(a.attach_id), piece)))
        .collect();
    for p in pending {
        assert_eq!(p.await.unwrap(), skein_proto::Reply::Json(Value::Null));
    }
    // The shell executed the command as typed: any swapped piece would
    // print something else.
    a.wait_text(&printed).await;
}

/// What a shell prints for its own terminal size, as `(typed, printed)`.
fn size_probe(rows: u16, cols: u16) -> (String, String) {
    let tag = unique("sz");
    if cfg!(windows) {
        (
            format!(
                "powershell -NoProfile -Command \"'sk796w{tag}' + [Console]::WindowWidth + 'x' + [Console]::WindowHeight\"\r\n"
            ),
            format!("sk796w{tag}{cols}x{rows}"),
        )
    } else {
        (
            format!("echo sk796w{tag}$(stty size)\r\n"),
            format!("sk796w{tag}{rows} {cols}"),
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resize_over_the_ordered_path_changes_what_the_shell_sees() {
    let e = raw();
    let client = e.client().await;
    let mut a = Attached::open(&client, 24, 80).await;
    let done = ordered(&client, pty_resize(&a.pty_id, Some(a.attach_id), 31, 97)).await;
    assert_eq!(done, Value::Null);

    // The shell itself says its window is now 97 columns by 31 rows.
    let (typed, printed) = size_probe(31, 97);
    a.type_in(&client, &typed).await;
    a.wait_text(&printed).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_byte_output_arrives_as_the_same_raw_utf8_bytes() {
    let e = raw();
    let client = e.client().await;
    let mut a = Attached::open(&client, 24, 80).await;
    let tag = unique("u8");
    let glyphs = "å€😀─│";
    let esc = if cfg!(windows) { "mark^er" } else { "mark''er" };
    a.type_in(&client, &format!("echo sk796-{esc}-{tag}-{glyphs}\r\n"))
        .await;
    let printed = format!("sk796-marker-{tag}-{glyphs}");
    a.wait_text(&printed).await;
    // On the wire it was bytes, not base64 or a JSON string.
    assert!(
        a.bytes
            .windows(glyphs.len())
            .any(|w| w == glyphs.as_bytes())
    );
    assert!(!a.text().contains("\\u"));
}

#[tokio::test(flavor = "multi_thread")]
async fn detaching_keeps_the_harness_running_and_a_new_connection_gets_output() {
    let e = raw();
    let a_client = e.client().await;
    let mut a = Attached::open(&a_client, 24, 80).await;
    let (typed, printed) = echo_pair("before");
    a.type_in(&a_client, &typed).await;
    a.wait_text(&printed).await;

    let gone = ordered(&a_client, detach(Some(a.attach_id))).await;
    assert_eq!(gone, json!(true));
    // The view's stream ends; anything printed now is not delivered to it.
    a.ended().await;
    let (typed2, printed2) = echo_pair("while-detached");
    e.d.pty.write(&a.pty_id, typed2.as_bytes()).unwrap();
    assert!(e.d.pty.is_alive(&a.pty_id));

    // A second view, over a new connection, reuses the process.
    let b_client = e.client().await;
    let mut b = Attached::open(&b_client, 24, 80).await;
    assert_eq!(b.reply["started"], json!(false));
    assert_eq!(b.pty_id, a.pty_id);
    assert!(b.attach_id > a.attach_id);
    let (typed3, printed3) = echo_pair("after");
    b.type_in(&b_client, &typed3).await;
    b.wait_text(&printed3).await;
    assert!(!a.text().contains(&printed2), "a detached view saw output");

    // A stale detach (the old attach id) leaves the new view attached.
    let stale = ordered(&b_client, detach(Some(a.attach_id))).await;
    assert_eq!(stale, json!(false));
    let (typed4, printed4) = echo_pair("still");
    b.type_in(&b_client, &typed4).await;
    b.wait_text(&printed4).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_disconnects_while_attached_leaves_the_pty_alive() {
    let e = raw();
    let a_client = e.client().await;
    let mut a = Attached::open(&a_client, 24, 80).await;
    let (typed, printed) = echo_pair("one");
    a.type_in(&a_client, &typed).await;
    a.wait_text(&printed).await;
    let pty_id = a.pty_id.clone();
    drop(a);
    drop(a_client);

    // The server notices the closed connection; the shell is untouched.
    let b_client = e.client().await;
    let mut b = Attached::open(&b_client, 24, 80).await;
    assert_eq!(b.reply["started"], json!(false));
    assert_eq!(b.pty_id, pty_id);
    let (typed2, printed2) = echo_pair("two");
    b.type_in(&b_client, &typed2).await;
    b.wait_text(&printed2).await;
    until("the pty is alive", || e.d.pty.is_alive(&pty_id)).await;
    assert_eq!(
        e.d.harness_runner.pty_id(HARNESS).as_deref(),
        Some(&*pty_id)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ensure_for_an_unknown_harness_is_refused_and_the_connection_lives() {
    let e = raw();
    let client = e.client().await;
    let mut bad = ensure(24, 80);
    if let skein_proto::Request::Runner(skein_proto::request::RunnerRequest::EnsureRunning {
        harness_id,
        ..
    }) = &mut bad
    {
        "nope".clone_into(harness_id);
    }
    let (answer, mut rx) = client.request_stream(bad, false).unwrap();
    let err = answer.await.unwrap_err();
    assert!(err.ends_with("no such harness in that room"), "{err}");
    assert_eq!(rx.recv().await, None::<StreamItem>);
    let a = Attached::open(&client, 24, 80).await;
    assert_eq!(a.reply["started"], json!(true));
}
