//! What the client does when the daemon is absent, vanishes or misbehaves
//! (#795): nothing hangs, everything in flight and later resolves to an error.

use serde_json::json;
use skein_client::{Client, ConnectError};
use skein_proto::request::FsRequest;
use skein_proto::wire::{Endpoint, FrameKind};
use skein_proto::{PROTO_VERSION, Request};

use super::support::{
    Raw, app_hello, read_frame, test_endpoint, within, write_frame, write_raw_frame,
};

fn ping(n: u32) -> Request {
    Request::Fs(FsRequest::ReadFileText {
        path: n.to_string(),
    })
}

/// A hand-written daemon: one listener on the OS endpoint, no server code.
struct FakeDaemon {
    #[cfg(windows)]
    server: tokio::net::windows::named_pipe::NamedPipeServer,
    #[cfg(unix)]
    listener: tokio::net::UnixListener,
}

impl FakeDaemon {
    fn bind(endpoint: &Endpoint) -> Self {
        #[cfg(windows)]
        {
            let Endpoint::Pipe(name) = endpoint else {
                panic!("not a pipe")
            };
            Self {
                server: skein_pipe::create_server(name, true).unwrap(),
            }
        }
        #[cfg(unix)]
        {
            let Endpoint::Socket(path) = endpoint else {
                panic!("not a socket")
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            Self {
                listener: tokio::net::UnixListener::bind(path).unwrap(),
            }
        }
    }

    /// Accepts one client and answers its hello with an ok reply.
    async fn accept(self) -> Raw {
        #[cfg(windows)]
        let mut stream: Raw = {
            self.server.connect().await.unwrap();
            Box::new(self.server)
        };
        #[cfg(unix)]
        let mut stream: Raw = Box::new(self.listener.accept().await.unwrap().0);

        let (header, _) = read_frame(&mut stream).await.unwrap();
        assert_eq!(header.kind, FrameKind::Hello);
        let reply = json!({
            "status": "ok", "protoVersion": PROTO_VERSION,
            "build": "fake", "instanceId": "fake-1", "daemonId": "fake-d", "hostName": "fake-host"
        });
        write_frame(
            &mut stream,
            FrameKind::HelloReply,
            0,
            &serde_json::to_vec(&reply).unwrap(),
        )
        .await;
        stream
    }
}

#[tokio::test]
async fn connecting_to_an_endpoint_nobody_listens_on_is_not_running() {
    let ep = test_endpoint();
    let err = within("connect", Client::connect(&ep.endpoint, app_hello()))
        .await
        .err()
        .expect("an error");
    assert!(matches!(err, ConnectError::NotRunning), "{err:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_stale_socket_file_nobody_listens_on_is_not_running() {
    let ep = test_endpoint();
    let Endpoint::Socket(path) = &ep.endpoint else {
        unreachable!()
    };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(path).unwrap());
    assert!(path.exists());
    let err = within("connect", Client::connect(&ep.endpoint, app_hello()))
        .await
        .err()
        .expect("an error");
    assert!(matches!(err, ConnectError::NotRunning), "{err:?}");
}

#[tokio::test]
async fn pending_and_later_requests_fail_and_closed_completes_when_the_daemon_drops_the_connection()
{
    let ep = test_endpoint();
    let daemon = FakeDaemon::bind(&ep.endpoint);
    let accepting = tokio::spawn(daemon.accept());
    let client = within("connect", Client::connect(&ep.endpoint, app_hello()))
        .await
        .unwrap();
    assert_eq!(client.build(), "fake");
    assert_eq!(client.instance_id(), "fake-1");
    let mut stream = within("accept", accepting).await.unwrap();

    let pending: Vec<_> = (1..=3).map(|n| client.request(ping(n))).collect();
    // The daemon has read at least the first request, then vanishes.
    assert_eq!(
        within("first request", read_frame(&mut stream))
            .await
            .unwrap()
            .0
            .kind,
        FrameKind::Request
    );
    drop(stream);

    for (i, p) in pending.into_iter().enumerate() {
        let err = within("pending", p).await.unwrap_err();
        assert!(err.contains("closed"), "request {i}: {err}");
    }
    within("closed()", client.closed()).await;
    let later = within("later", client.request(ping(9))).await.unwrap_err();
    assert!(later.contains("closed"), "{later}");
    // closed() stays complete for a late subscriber.
    within("closed() again", client.closed()).await;
}

#[tokio::test]
async fn a_daemon_that_breaks_the_protocol_ends_the_connection_for_the_client() {
    let ep = test_endpoint();
    let daemon = FakeDaemon::bind(&ep.endpoint);
    let accepting = tokio::spawn(daemon.accept());
    let client = within("connect", Client::connect(&ep.endpoint, app_hello()))
        .await
        .unwrap();
    let mut stream = within("accept", accepting).await.unwrap();

    let pending = client.request(ping(1));
    // An unknown kind byte.
    write_raw_frame(&mut stream, 0x7f, 1, 0, b"").await;
    assert!(within("pending", pending).await.is_err());
    within("closed()", client.closed()).await;
    assert!(within("later", client.request(ping(2))).await.is_err());
}

#[tokio::test]
async fn a_response_on_an_unknown_channel_is_ignored_and_the_connection_goes_on() {
    let ep = test_endpoint();
    let daemon = FakeDaemon::bind(&ep.endpoint);
    let accepting = tokio::spawn(daemon.accept());
    let client = within("connect", Client::connect(&ep.endpoint, app_hello()))
        .await
        .unwrap();
    let mut stream = within("accept", accepting).await.unwrap();

    let first = client.request(ping(1));
    let (header, _) = within("request", read_frame(&mut stream)).await.unwrap();
    write_frame(&mut stream, FrameKind::ResponseJson, 9999, br#"{"ok":0}"#).await;
    write_frame(
        &mut stream,
        FrameKind::ResponseJson,
        header.channel,
        br#"{"ok":"yes"}"#,
    )
    .await;
    assert_eq!(
        within("answer", first).await,
        Ok(skein_proto::Reply::Json(json!("yes")))
    );
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_never_answers_the_hello_times_out_the_client_instead_of_hanging() {
    // The fake daemon accepts and stays silent; the clock is paused, so the
    // client's five second handshake timeout costs no real time.
    let ep = test_endpoint();
    let daemon = FakeDaemon::bind(&ep.endpoint);
    let silent = tokio::spawn(async move {
        #[cfg(windows)]
        {
            let server = daemon.server;
            server.connect().await.unwrap();
            std::future::pending::<()>().await;
        }
        #[cfg(unix)]
        {
            let _keep = daemon.listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        }
    });
    let err = Client::connect(&ep.endpoint, app_hello())
        .await
        .err()
        .expect("an error");
    assert!(matches!(err, ConnectError::Timeout), "{err:?}");
    silent.abort();
}
