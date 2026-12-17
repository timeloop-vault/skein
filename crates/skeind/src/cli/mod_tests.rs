use std::io::{self, Write};

use super::*;

#[test]
fn exit_status_maps_the_outcome() {
    assert_eq!(exit_status(&Ok(())), 0);
    assert_eq!(exit_status(&Err(CliError::from("boom".to_owned()))), 1);
    assert_eq!(
        exit_status(&Err(CliError::NotRunning("gone".to_owned()))),
        EXIT_NOT_RUNNING
    );
    assert_eq!(EXIT_NOT_RUNNING, 3);
}

struct FailWrite;

impl Write for FailWrite {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FailFlush(Vec<u8>);

impl Write for FailFlush {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("flush failed"))
    }
}

#[test]
fn the_unusable_stdout_message_names_stdout_and_carries_no_secret() {
    assert!(!STDOUT_UNUSABLE.contains("skeinpair1"));
    assert!(STDOUT_UNUSABLE.contains("stdout"));
}

#[test]
fn a_failing_write_is_an_error() {
    assert!(write_line(&mut FailWrite, "line").is_err());
}

#[test]
fn a_failing_flush_is_an_error() {
    let mut w = FailFlush(Vec::new());
    assert!(write_line(&mut w, "line").is_err());
}

#[test]
fn the_line_and_a_newline_are_written() {
    let mut out: Vec<u8> = Vec::new();
    write_line(&mut out, "hello").unwrap();
    assert_eq!(out, b"hello\n");
}

#[test]
fn the_failure_messages_never_hold_a_pairing_string() {
    let sample = skein_proto::devices::format_pairing_string("samplecode", &"ab".repeat(32));
    for msg in [PAIRING_NOT_WRITTEN, STDOUT_FAILED] {
        assert!(!msg.contains(&sample), "{msg}");
        assert!(!msg.contains("skeinpair1"), "{msg}");
        assert!(!msg.contains("samplecode"), "{msg}");
    }
}
