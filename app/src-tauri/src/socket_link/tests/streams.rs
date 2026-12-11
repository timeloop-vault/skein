//! Streams opened through `SocketLink::request`: typed delivery, and what
//! happens when either end gives up.

use std::time::Duration;

use serde_json::{Value, json, to_value};
use skein_daemon::harness_events_claude::ClaudeEvent;
use skein_daemon::harness_events_opencode::OpencodeEvent;
use skein_daemon::pty::PtyEvent;

use super::*;
use crate::socket_test_support::{opencode_attach, wait_until};

#[tokio::test]
async fn pty_stream_delivers_data_grid_and_exit_in_order() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<PtyEvent>();

    let response = link
        .request(ensure_running(), Some(ClientStream::Pty(Box::new(sink))))
        .await;
    assert_eq!(response, pong());
    assert_eq!(server.daemon.calls(), vec!["request"]);

    let ClientStream::Pty(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    let sent = vec![
        PtyEvent::Data {
            chunk: "h\u{e9}llo \u{4e16}\u{754c} \u{1f980}\r\n".into(),
        },
        PtyEvent::Grid {
            rows: 30,
            cols: 100,
        },
        PtyEvent::Data {
            chunk: "\u{1b}[31mred\u{1b}[0m".into(),
        },
        PtyEvent::Exit { code: Some(3) },
    ];
    for event in &sent {
        daemon_sink.send(event.clone()).unwrap();
    }
    probe.wait_len(sent.len()).await;
    assert_eq!(probe.items(), sent);
}

#[tokio::test]
async fn unit_stream_delivers_a_tick() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<()>();

    let response = link
        .request(watch_start(), Some(ClientStream::Unit(Box::new(sink))))
        .await;
    assert_eq!(response, pong());
    let ClientStream::Unit(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink.send(()).unwrap();
    probe.wait_len(1).await;
}

#[tokio::test]
async fn claude_stream_delivers_an_event() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<ClaudeEvent>();

    let response = link
        .request(claude_attach(), Some(ClientStream::Claude(Box::new(sink))))
        .await;
    assert_eq!(response, pong());
    let ClientStream::Claude(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink
        .send(ClaudeEvent::ToolUseStart {
            name: "Edit".into(),
        })
        .unwrap();
    probe.wait_len(1).await;
    let got: Vec<Value> = probe.items().iter().map(|e| to_value(e).unwrap()).collect();
    assert_eq!(got, vec![json!({"kind": "tool_use_start", "name": "Edit"})]);
}

#[tokio::test]
async fn opencode_stream_delivers_an_event() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<OpencodeEvent>();

    let response = link
        .request(
            opencode_attach(),
            Some(ClientStream::Opencode(Box::new(sink))),
        )
        .await;
    assert_eq!(response, pong());
    let ClientStream::Opencode(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink.send(OpencodeEvent::Connected).unwrap();
    probe.wait_len(1).await;
    let got: Vec<Value> = probe.items().iter().map(|e| to_value(e).unwrap()).collect();
    assert_eq!(got, vec![json!({"kind": "connected"})]);
}

#[tokio::test]
async fn a_failing_client_sink_stops_the_forwarder_and_the_daemon_sink() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<()>();

    link.request(watch_start(), Some(ClientStream::Unit(Box::new(sink))))
        .await
        .unwrap();
    let ClientStream::Unit(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink.send(()).unwrap();
    probe.wait_len(1).await;

    probe.refuse();
    // The next item makes the forwarder drop the sink and the receiver; the
    // receiver's drop closes the stream on the daemon, whose sink then fails.
    let mut failed = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        if daemon_sink.send(()).is_err() {
            failed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(failed, "the daemon-side sink kept accepting items");
    wait_until("the forwarder to drop the sink", || probe.is_dropped()).await;
    assert_eq!(probe.len(), 1);
}

#[tokio::test]
async fn the_forwarder_ends_when_the_daemon_drops_its_sink() {
    let server = TestServer::start();
    let link = link_to(&server).await;
    let (sink, probe) = recording::<PtyEvent>();

    link.request(ensure_running(), Some(ClientStream::Pty(Box::new(sink))))
        .await
        .unwrap();
    let ClientStream::Pty(daemon_sink) = server.daemon.take_stream() else {
        panic!("the daemon was handed a stream of another kind");
    };
    daemon_sink.send(PtyEvent::Exit { code: None }).unwrap();
    probe.wait_len(1).await;
    assert!(!probe.is_dropped());

    drop(daemon_sink);
    wait_until("the forwarder to end", || probe.is_dropped()).await;
}

#[tokio::test]
async fn the_page_generation_of_a_stream_command_reaches_the_registry() {
    use crate::commands::link::{Link, call_json_stream};

    let server = TestServer::start();
    let page_streams: Arc<PageStreams> = Arc::default();
    let link: Link = Arc::new(SocketLink::new(
        server.connect().await,
        tokio::runtime::Handle::current(),
        Arc::clone(&page_streams),
    ));
    let unit = || ClientStream::Unit(Box::new(recording::<()>().0));
    assert_eq!(page_streams.reset(), (0, 1));

    // A command from the previous page (generation 0) lands after the reset:
    // its forwarder is closed on registration and never recorded.
    call_json_stream(&link, watch_start(), unit(), Some(0))
        .await
        .unwrap();
    assert_eq!(page_streams.reset(), (0, 2));

    // One from the current page survives until the next reset.
    call_json_stream(&link, watch_start(), unit(), Some(2))
        .await
        .unwrap();
    // One with no generation counts as the current page.
    call_json_stream(&link, watch_start(), unit(), None)
        .await
        .unwrap();
    assert_eq!(page_streams.reset(), (2, 3));
}
