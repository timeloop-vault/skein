//! The secret-holding `log` records of tungstenite never reach the log.

use std::io::Write;
use std::sync::{Arc, Mutex};

use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::generate_request;

use super::*;

const TOKEN: &str = "s3cr3t-peer-token";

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

fn logged(rust_log: &str) -> String {
    let buffer = Buffer::default();
    let writer = buffer.clone();
    let subscriber = subscriber(EnvFilter::new(rust_log), move || writer.clone());
    tracing::subscriber::with_default(subscriber, || {
        // What the client prints for every upgrade request, by the real code.
        let mut request = "ws://127.0.0.1:1/ws".into_client_request().unwrap();
        let bearer = format!("Bearer {TOKEN}").parse().unwrap();
        request.headers_mut().insert("authorization", bearer);
        generate_request(request).unwrap();
        log::trace!(target: "tungstenite::handshake::client", "Request: {TOKEN}");
        log::trace!(target: "tungstenite::protocol", "Received message {TOKEN}");
        log::trace!(target: "tungstenite::protocol::frame", "writing frame {TOKEN}");
        log::trace!(target: "tungstenite::handshake::machine", "CONTROL");
    });
    let bytes = buffer.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn no_rust_log_value_shows_a_token() {
    // `log` records reach the subscriber as in `init`. Only the first
    // logger of the process counts, so the result does not matter.
    let _ = tracing_log::LogTracer::init();
    log::set_max_level(log::LevelFilter::Trace);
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
    // The bridge works: a harmless record of the same crate does show.
    assert!(logged("trace").contains("CONTROL"));
}
