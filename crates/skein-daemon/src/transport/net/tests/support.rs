//! Fixture and client helpers of the network listener tests (#978).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use futures_util::{SinkExt, StreamExt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject};
use skein_proto::{Request, Response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{WebSocketStream, client_async};

use super::super::tls::ring_provider;
use super::super::{NetConfig, NetLimits, NetListener, server_config};
use crate::client_router::ClientRouter;
use crate::db::test_support::fresh_db;
use crate::devices::Devices;
use crate::dispatch::{ClientStream, RequestContext};
use crate::event_seq::SeqEventSink;
use crate::tls_identity::TlsIdentity;
use crate::transport::tests::support::{FakeLink, Raw, events, info};
use crate::transport::{DaemonLink, HelloInfo};

/// Accepts exactly one certificate, by its DER bytes, and checks handshake
/// signatures with the ring provider: what the real client does (it pins the
/// key; the test pins the whole certificate, which is the same one).
#[derive(Debug)]
struct PinnedCert {
    der: CertificateDer<'static>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if end_entity.as_ref() == self.der.as_ref() {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "certificate is not the pinned one".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// A TLS connector trusting exactly the certificate in `cert_pem`.
pub fn pinned_connector(cert_pem: &str) -> TlsConnector {
    let provider = ring_provider();
    let verifier = PinnedCert {
        der: CertificateDer::from_pem_slice(cert_pem.as_bytes()).unwrap(),
        algorithms: provider.signature_verification_algorithms,
    };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    TlsConnector::from(Arc::new(config))
}

/// A [`FakeLink`] that also answers requests carrying a remote context, and
/// counts every request that reaches it by any path.
pub struct RemoteLink {
    pub inner: Arc<FakeLink>,
    pub calls: AtomicUsize,
    pub contexts: parking_lot::Mutex<Vec<RequestContext>>,
    /// The client ids `client_closed` was called with.
    pub closed: parking_lot::Mutex<Vec<u64>>,
}

impl RemoteLink {
    pub fn new(inner: Arc<FakeLink>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            calls: AtomicUsize::new(0),
            contexts: parking_lot::Mutex::new(Vec::new()),
            closed: parking_lot::Mutex::new(Vec::new()),
        })
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn note(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

impl DaemonLink for RemoteLink {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.note();
        self.inner.request(request, stream)
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.note();
        self.inner.request_now(request, stream)
    }

    fn request_with(
        &self,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.contexts.lock().push(ctx);
        self.note();
        self.inner.request(request, stream)
    }

    fn client_closed(&self, client: u64) {
        self.closed.lock().push(client);
    }

    fn request_now_with(
        &self,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> Response {
        self.contexts.lock().push(ctx);
        self.note();
        self.inner.request_now(request, stream)
    }
}

/// A listener on 127.0.0.1:0 over a temp device db and TLS identity.
pub struct Net {
    pub addr: SocketAddr,
    pub devices: Devices,
    pub link: Arc<RemoteLink>,
    pub cert_pem: String,
    /// Lowercase hex SHA-256 of the identity's public key, as in a pairing string.
    pub key_hash: String,
    /// The sink the listener stamps and subscribes from.
    pub events: Arc<SeqEventSink>,
    stop: Option<oneshot::Sender<()>>,
    pub task: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

/// Limits with no lockout after a failed attempt, for tests that make several
/// bad requests from the one loopback address.
pub fn no_lockout() -> NetLimits {
    NetLimits {
        rate_base_delay: std::time::Duration::ZERO,
        rate_max_delay: std::time::Duration::ZERO,
        ..NetLimits::default()
    }
}

pub async fn start(link: Arc<RemoteLink>, limits: NetLimits) -> Net {
    start_with(link.clone(), link, limits).await
}

/// [`start`] with another handler behind the listener (the real dispatcher,
/// say); `link` is then only a placeholder in `Net::link`.
pub async fn start_with(
    handler: Arc<dyn DaemonLink>,
    link: Arc<RemoteLink>,
    limits: NetLimits,
) -> Net {
    start_with_devices(handler, link, limits, None).await
}

/// [`start_with`] over the given device store (the real dispatcher's, so a
/// `revoke` request reaches the store the listener checks), else a fresh one.
pub async fn start_with_devices(
    handler: Arc<dyn DaemonLink>,
    link: Arc<RemoteLink>,
    limits: NetLimits,
    shared: Option<Devices>,
) -> Net {
    start_full(handler, link, limits, shared, info(), None).await
}

/// [`start_with_devices`] with what the daemon says about itself and the
/// router its clients are registered in.
pub async fn start_full(
    handler: Arc<dyn DaemonLink>,
    link: Arc<RemoteLink>,
    limits: NetLimits,
    shared: Option<Devices>,
    hello: HelloInfo,
    clients: Option<Arc<ClientRouter>>,
) -> Net {
    let (dir, db) = fresh_db();
    let devices = shared.unwrap_or_else(|| Devices::new(Arc::new(db)));
    let identity = TlsIdentity::load_or_create(dir.path()).unwrap();
    let claimed = NetListener::bind("127.0.0.1:0".parse().unwrap())
        .await
        .unwrap();
    let addr = claimed.local_addr().unwrap();
    let events = events();
    let listener = claimed.attach(
        handler,
        hello,
        Arc::clone(&events),
        clients,
        NetConfig {
            devices: devices.clone(),
            tls: server_config(&identity).unwrap(),
            limits,
        },
    );
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(listener.serve_until(async {
        let _ = stopped.await;
    }));
    Net {
        addr,
        devices,
        link,
        cert_pem: identity.cert_pem().to_owned(),
        key_hash: identity.spki_sha256_hex().to_owned(),
        events,
        stop: Some(stop),
        task,
        _dir: dir,
    }
}

impl Net {
    /// Pairs a new device and returns its id and token.
    pub fn pair(&self) -> (String, String) {
        let now = crate::review::now_ms();
        let opened = self.devices.open_pairing(None, None, now).unwrap();
        let paired = self
            .devices
            .redeem(opened.code.expose(), None, now)
            .unwrap();
        (paired.device_id, paired.token.expose().to_owned())
    }

    /// Mints a peer credential of the daemon `peer` on the daemon `own`,
    /// for the device `minted_by`; returns the credential id and the token.
    pub fn mint_peer(&self, own: &str, peer: &str, minted_by: Option<&str>) -> (String, String) {
        let minted = self
            .devices
            .mint_peer(own, peer, "peer", minted_by, crate::review::now_ms())
            .unwrap();
        (minted.credential_id, minted.token.expose().to_owned())
    }

    /// Pairs a device whose token is already expired.
    pub fn pair_expired(&self) -> String {
        let past = crate::review::now_ms() - 60_000;
        let opened = self.devices.open_pairing(None, Some(1), past).unwrap();
        let paired = self
            .devices
            .redeem(opened.code.expose(), None, past)
            .unwrap();
        paired.token.expose().to_owned()
    }

    /// The listener's address as the `host:port` string a client takes.
    pub fn host_port(&self) -> String {
        self.addr.to_string()
    }

    /// Opens a pairing with the host's own name (if any) and returns its code.
    pub fn open_pairing(&self, name: Option<&str>) -> String {
        self.devices
            .open_pairing(name.map(str::to_owned), None, crate::review::now_ms())
            .unwrap()
            .code
            .expose()
            .to_owned()
    }

    /// Asks the listener to shut down.
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }

    /// TLS connected, no HTTP sent yet.
    pub async fn tls(&self) -> tokio_rustls::client::TlsStream<TcpStream> {
        self.try_tls().await.unwrap()
    }

    /// [`Net::tls`] that reports a refused connection or handshake.
    pub async fn try_tls(&self) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
        let tcp = TcpStream::connect(self.addr).await?;
        let name = ServerName::try_from("skeind").unwrap();
        pinned_connector(&self.cert_pem).connect(name, tcp).await
    }

    /// The WebSocket handshake, with `Authorization: Bearer <token>` when
    /// given.
    pub async fn ws(
        &self,
        token: Option<&str>,
    ) -> Result<WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>, tungstenite::Error>
    {
        let mut request = format!("ws://{}/ws", self.addr)
            .into_client_request()
            .unwrap();
        if let Some(token) = token {
            request
                .headers_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
        }
        client_async(request, self.tls().await)
            .await
            .map(|(ws, _)| ws)
    }

    /// A WebSocket with a good token, presented as the byte stream the frame
    /// helpers of `transport/tests/support.rs` read and write.
    pub async fn raw(&self, token: &str) -> Raw {
        ws_as_bytes(self.ws(Some(token)).await.unwrap())
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The client half of D9: bytes written become binary messages of at most
/// `chunk` bytes, binary messages read become bytes. A pump task ends when
/// either side closes.
pub fn ws_as_bytes_chunked<S>(ws: WebSocketStream<S>, chunk: usize) -> Raw
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mine, theirs) = tokio::io::duplex(64 * 1024);
    let (mut read_theirs, mut write_theirs) = tokio::io::split(theirs);
    let (mut sink, mut stream) = ws.split();
    tokio::spawn(async move {
        let mut buf = vec![0u8; chunk];
        loop {
            tokio::select! {
                n = read_theirs.read(&mut buf) => match n {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if sink.send(Message::binary(buf[..n].to_vec())).await.is_err() {
                            break;
                        }
                    }
                },
                m = stream.next() => match m {
                    Some(Ok(Message::Binary(b))) => {
                        if write_theirs.write_all(&b).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => break,
                },
            }
        }
        let _ = sink.close().await;
    });
    Box::new(mine)
}

pub fn ws_as_bytes<S>(ws: WebSocketStream<S>) -> Raw
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    ws_as_bytes_chunked(ws, 16 * 1024)
}

/// The HTTP status of a refused handshake.
pub fn refused_status(err: &tungstenite::Error) -> u16 {
    match err {
        tungstenite::Error::Http(response) => response.status().as_u16(),
        other => panic!("not an HTTP refusal: {other}"),
    }
}

/// What a refused handshake showed: status, `Retry-After` in seconds and the
/// body length.
pub fn refusal_of(err: &tungstenite::Error) -> (u16, Option<u64>, usize) {
    match err {
        tungstenite::Error::Http(response) => (
            response.status().as_u16(),
            response
                .headers()
                .get("retry-after")
                .map(|v| v.to_str().unwrap().parse().unwrap()),
            response.body().as_ref().map_or(0, Vec::len),
        ),
        other => panic!("not an HTTP refusal: {other}"),
    }
}
