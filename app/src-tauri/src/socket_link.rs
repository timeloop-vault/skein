//! A [`DaemonLink`] over skeind's local socket (#795).
//!
//! `SocketLink` wraps a connected `skein_client::Client`, so the commands'
//! managed `Link` can later point at a daemon in another process. It lives
//! here because `DaemonLink` and `ClientStream` belong to `skein-daemon`,
//! which `skein-client` must not depend on; the app is the one crate that
//! sees both.
//!
//! Nothing constructs it in production until the cutover (#800): the app
//! still runs the daemon in-process. Only plain requests travel yet.
//! #796 adds streaming commands (a request with a `ClientStream`) and the
//! synchronous `request_now` path, which both answer an error until then.

use std::future::Future;
use std::pin::Pin;

use skein_client::Client;
use skein_daemon::dispatch::ClientStream;
use skein_daemon::transport::DaemonLink;
use skein_proto::{Request, Response};

/// The daemon behind a socket connection.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
pub(crate) struct SocketLink {
    client: Client,
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "nothing builds a SocketLink until the cutover, #800"
    )
)]
impl SocketLink {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }
}

impl DaemonLink for SocketLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
        if stream.is_some() {
            let name = request.name_parts();
            return Box::pin(async move {
                Err(format!("{name}: streams over the socket arrive with #796"))
            });
        }
        Box::pin(self.client.request(request))
    }

    fn request_now(&self, request: Request, _stream: Option<ClientStream>) -> Response {
        Err(format!(
            "{}: synchronous requests over the socket arrive with #796",
            request.name_parts()
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use skein_daemon::stream_sink::StreamSink;
    use skein_daemon::transport::HelloInfo;
    use skein_daemon::transport::SocketServer;
    use skein_proto::request::{FsRequest, Reply};
    use skein_proto::wire::{ClientKind, Endpoint, Hello};

    use super::*;

    /// Answers every request with "pong".
    struct Pong;

    impl DaemonLink for Pong {
        fn request(
            &self,
            _: Request,
            _: Option<ClientStream>,
        ) -> Pin<Box<dyn Future<Output = Response> + Send>> {
            Box::pin(async { Ok(Reply::Json(json!("pong"))) })
        }

        fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
            Ok(Reply::Json(json!("pong")))
        }
    }

    struct NullSink;

    impl StreamSink<()> for NullSink {
        fn send(&self, (): ()) -> Result<(), String> {
            Ok(())
        }
    }

    fn read_request() -> Request {
        Request::Fs(FsRequest::ReadFileText { path: "p".into() })
    }

    #[cfg(windows)]
    fn endpoint() -> (Endpoint, ()) {
        use std::sync::atomic::{AtomicU32, Ordering};

        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            r"\\.\pipe\skein-socket-link-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        (Endpoint::Pipe(name), ())
    }

    #[cfg(unix)]
    fn endpoint() -> (Endpoint, tempfile::TempDir) {
        let dir = tempfile::Builder::new().prefix("sk").tempdir().unwrap();
        (Endpoint::Socket(dir.path().join("run").join("s.sock")), dir)
    }

    #[tokio::test]
    async fn socket_link_round_trips_and_refuses_what_waits_for_796() {
        let (ep, _keep) = endpoint();
        let info = HelloInfo {
            build: "test".to_owned(),
            instance_id: "test".to_owned(),
        };
        let server = SocketServer::bind(&ep, Arc::new(Pong), info).unwrap();
        let task = tokio::spawn(server.serve());
        let client = Client::connect(&ep, Hello::new(ClientKind::App, vec![]))
            .await
            .unwrap();
        let link = SocketLink::new(client);

        assert_eq!(
            link.request(read_request(), None).await,
            Ok(Reply::Json(json!("pong")))
        );

        let err = link.request_now(read_request(), None).unwrap_err();
        assert!(err.contains("fs") && err.contains("#796"), "{err}");

        let stream = ClientStream::Unit(Box::new(NullSink));
        let err = link
            .request(read_request(), Some(stream))
            .await
            .unwrap_err();
        assert!(err.contains("fs") && err.contains("#796"), "{err}");

        task.abort();
    }
}
