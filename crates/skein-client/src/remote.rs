//! Connecting to a remote skeind (#980): TCP, pinned-key TLS, the WebSocket
//! upgrade with the device token, then the ordinary hello over the WebSocket
//! presented as a byte stream (`ws_stream`).

use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::crypto::CryptoProvider;
use skein_proto::wire::{Hello, RemoteEndpoint};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::connect::{DaemonInfo, handshake};
use crate::error::{ConnectError, status_error};
use crate::tls::{self, KeyPin, PinnedTls};
use crate::ws_stream::{PIPE_CAPACITY, ReasonSlot, Timings, pump};

/// TCP, TLS and the upgrade together must finish within this.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The largest WebSocket message or frame accepted. The server sends at most
/// 64 KiB per message; this only bounds what a misbehaving peer can make us
/// buffer.
const MAX_WS_MESSAGE: usize = 4 * 1024 * 1024;

/// An open, handshaken remote connection: the pipe end the `Client` runs on
/// and the slot the pump records a server close reason in.
pub(crate) struct Remote {
    pub stream: DuplexStream,
    pub info: DaemonInfo,
    pub reason: ReasonSlot,
}

pub(crate) async fn open(r: &RemoteEndpoint, hello: &Hello) -> Result<Remote, ConnectError> {
    let invalid = |m: &str| ConnectError::InvalidEndpoint(m.to_string());
    let pin = KeyPin::parse(&r.key_hash)
        .ok_or_else(|| invalid("the key hash is not 64 lowercase hex characters"))?;
    if r.addr.trim().is_empty() {
        return Err(invalid("the address is empty"));
    }
    let mut request = format!("ws://{}/ws", r.addr)
        .into_client_request()
        .map_err(|_| invalid("the address is not usable"))?;
    let bearer = format!("Bearer {}", r.token)
        .parse()
        .map_err(|_| invalid("the token cannot be sent as a header"))?;
    request.headers_mut().insert("authorization", bearer);
    let tls = setup_tls(&tls::ring_provider(), pin)?;

    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_WS_MESSAGE))
        .max_frame_size(Some(MAX_WS_MESSAGE));
    let upgraded = async {
        let tls_stream = open_tls(&r.addr, &tls).await?;
        tokio_tungstenite::client_async_with_config(request, tls_stream, Some(config))
            .await
            .map(|(ws, _)| ws)
            .map_err(upgrade_error)
    };
    let ws = tokio::time::timeout(CONNECT_TIMEOUT, upgraded)
        .await
        .map_err(|_| ConnectError::Timeout)??;

    hello_over_pump(ws, hello).await
}

/// The pinned TLS config, built locally before any network I/O.
pub(crate) fn setup_tls(
    provider: &Arc<CryptoProvider>,
    pin: KeyPin,
) -> Result<PinnedTls, ConnectError> {
    tls::pinned_with(provider, pin).map_err(|e| ConnectError::TlsSetup(e.to_string()))
}

/// Runs the pump over `ws` and the hello over its pipe. A failed hello is
/// `Closed` when the host closed the WebSocket with a [`CloseReason`](crate::CloseReason):
/// the pump sets the reason slot before it drops its pipe ends, and the hello
/// can only fail on the pipe (EOF or broken pipe) after that drop, so the slot
/// is already readable here.
pub(crate) async fn hello_over_pump<S>(
    ws: WebSocketStream<S>,
    hello: &Hello,
) -> Result<Remote, ConnectError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let reason: ReasonSlot = Arc::new(OnceLock::new());
    let (mut client_end, pump_end) = tokio::io::duplex(PIPE_CAPACITY);
    tokio::spawn(pump(ws, pump_end, Timings::default(), Arc::clone(&reason)));
    match handshake(&mut client_end, hello).await {
        Ok(info) => Ok(Remote {
            stream: client_end,
            info,
            reason,
        }),
        Err(e) => Err(reason.get().copied().map_or(e, ConnectError::Closed)),
    }
}

/// TCP then the pinned-key TLS handshake, shared by the WebSocket connect and
/// the pairing call. A key other than the pinned one fails the handshake
/// itself, so nothing is sent over the connection before the pin is verified.
pub(crate) async fn open_tls(
    addr: &str,
    tls: &PinnedTls,
) -> Result<TlsStream<TcpStream>, ConnectError> {
    let tcp = TcpStream::connect(addr).await.map_err(ConnectError::Io)?;
    tcp.set_nodelay(true).map_err(ConnectError::Io)?;
    match tls.connector.connect(tls::server_name(), tcp).await {
        Ok(s) => Ok(s),
        Err(e) if tls.mismatch.load(Ordering::SeqCst) => {
            tracing::debug!("pinned key mismatch: {e}");
            Err(ConnectError::KeyMismatch)
        }
        Err(e) => Err(ConnectError::Tls(e.to_string())),
    }
}

/// A failed upgrade: an HTTP answer maps by status, the rest is IO or a
/// protocol fault.
fn upgrade_error(e: WsError) -> ConnectError {
    match e {
        WsError::Http(response) => {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok());
            status_error(response.status().as_u16(), retry_after)
        }
        WsError::Io(e) => ConnectError::Io(e),
        other => ConnectError::Protocol(other.to_string()),
    }
}
