use super::*;

#[test]
fn the_ring_keeps_only_the_last_bytes() {
    let mut ring = TailRing::default();
    ring.push(&vec![b'a'; TAIL_BYTES]);
    ring.push(b"tail");
    assert_eq!(ring.bytes.len(), TAIL_BYTES);
    assert!(ring.bytes.ends_with(b"aatail"));
    ring.push(&vec![b'z'; TAIL_BYTES * 3]);
    assert_eq!(ring.bytes.len(), TAIL_BYTES);
    assert!(ring.bytes.iter().all(|b| *b == b'z'));
}

#[test]
fn describe_is_one_line_and_names_the_exit() {
    let w = ChildWatch::default();
    assert_eq!(w.describe(), "still running");
    w.push_stderr(b"skeind: another daemon\r\n\r\n  (pid 7)\n");
    w.set_exit("exited with code 1".to_owned());
    assert!(w.has_exited());
    assert_eq!(
        w.describe(),
        "exited with code 1: skeind: another daemon (pid 7)"
    );
}

#[test]
fn describe_keeps_the_head_whole_and_the_end_of_a_long_stderr() {
    let w = ChildWatch::default();
    let mut text = "usage line\n".repeat(100);
    text.push_str("END\n");
    w.push_stderr(text.as_bytes());
    w.set_exit("exited with code 2".to_owned());
    let d = w.describe();
    assert!(d.starts_with("exited with code 2: …"), "{d}");
    assert!(d.ends_with("END"), "{d}");
    assert!(d.chars().count() <= DESCRIBE_CHARS);
}

#[test]
fn a_wrapped_ring_drops_the_partial_first_line() {
    let mut ring = TailRing::default();
    ring.push("é".repeat(TAIL_BYTES).as_bytes());
    ring.push(b"\nwhole line\nlast\n");
    assert_eq!(ring.one_line(), "whole line last");
    let mut cut = TailRing::default();
    cut.push(&[0xA9]);
    cut.wrapped = true;
    cut.push(b"ok");
    assert_eq!(cut.one_line(), "ok");
}

#[test]
fn a_real_child_reports_its_stderr_and_exit_code() {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/c", "echo boom 1>&2 & exit 1"]);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", "echo boom >&2; exit 1"]);
        c
    };
    let child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    let w = watch(child);
    let start = std::time::Instant::now();
    while !w.has_exited() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(w.describe(), "exited with code 1: boom");
}
