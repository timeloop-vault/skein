//! The secret-holding `log` records of tungstenite never reach the log.
//! Records go through `tracing_log::format_trace`, what its global logger
//! calls: installing that logger here would break the tests that install a
//! global subscriber. `skeind`'s test runs tungstenite's own code.

use std::io::Write;
use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;

use super::subscriber;

const TOKEN: &str = "s3cr3t-device-token";

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn send(target: &str, text: &str) {
    tracing_log::format_trace(
        &log::Record::builder()
            .level(log::Level::Trace)
            .target(target)
            .args(format_args!("Request: {text}"))
            .build(),
    )
    .unwrap();
}

fn logged(rust_log: &str) -> String {
    let buffer = Buffer::default();
    let writer = buffer.clone();
    let subscriber = subscriber(EnvFilter::new(rust_log), move || writer.clone());
    tracing::subscriber::with_default(subscriber, || {
        send("tungstenite::handshake::client", TOKEN);
        send("tungstenite::protocol", TOKEN);
        send("tungstenite::protocol::frame", TOKEN);
        send("tungstenite::handshake::machine", "CONTROL");
    });
    let bytes = buffer.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn no_rust_log_value_shows_a_token() {
    for rust_log in [
        "trace",
        "tungstenite=trace",
        "tungstenite::handshake::client=trace",
        "info,tungstenite::protocol=trace",
        "trace,tungstenite::protocol::frame=trace",
    ] {
        let text = logged(rust_log);
        assert!(!text.contains(TOKEN), "RUST_LOG={rust_log}: {text}");
    }
    // The records do arrive: a harmless record of the same crate does show.
    assert!(logged("trace").contains("CONTROL"));
}
