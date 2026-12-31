//! Opening the OS stream and the hello handshake. The stream type is the only
//! OS-specific part; the handshake is generic over it.

use std::time::Duration;

use skein_proto::PROTO_VERSION;
use skein_proto::wire::{
    Endpoint, FrameKind, Hello, HelloReply, HostOs, parse_hello_reply, peek_proto_version,
    refused_message,
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::error::ConnectError;
use crate::frame_io::{FrameError, read_frame, write_frame};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// What the daemon said about itself in an accepted hello.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonInfo {
    pub build: String,
    pub instance_id: String,
    pub daemon_id: String,
    pub host_name: String,
    /// `None` when the daemon did not say.
    pub os: Option<HostOs>,
}

/// Opens the endpoint's stream and handshakes.
pub async fn open(
    endpoint: &Endpoint,
    hello: &Hello,
) -> Result<
    (
        impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        DaemonInfo,
    ),
    ConnectError,
> {
    let mut stream = open_stream(endpoint).await?;
    let info = handshake(&mut stream, hello).await?;
    Ok((stream, info))
}

#[cfg(windows)]
async fn open_stream(
    endpoint: &Endpoint,
) -> Result<tokio::net::windows::named_pipe::NamedPipeClient, ConnectError> {
    use tokio::net::windows::named_pipe::ClientOptions;
    use tokio::time::{Instant, sleep};

    // All pipe instances are busy: the daemon is between accepts. Retry
    // briefly, bounded.
    const ERROR_PIPE_BUSY: i32 = 231;
    const BUSY_WAIT: Duration = Duration::from_secs(2);

    let Endpoint::Pipe(name) = endpoint else {
        return Err(ConnectError::Protocol(format!(
            "endpoint {endpoint} is not a named pipe"
        )));
    };
    let deadline = Instant::now() + BUSY_WAIT;
    let client = loop {
        match ClientOptions::new().open(name) {
            Ok(c) => break c,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline => {
                sleep(Duration::from_millis(25)).await;
            }
            Err(e) => return Err(e.into()),
        }
    };
    // A squatter that created the pipe first must not receive requests.
    if !skein_pipe::pipe_owner_is_current_user(&client)? {
        return Err(ConnectError::NotOwner);
    }
    Ok(client)
}

#[cfg(unix)]
async fn open_stream(endpoint: &Endpoint) -> Result<tokio::net::UnixStream, ConnectError> {
    let Endpoint::Socket(path) = endpoint else {
        return Err(ConnectError::Protocol(format!(
            "endpoint {endpoint} is not a unix socket"
        )));
    };
    // No owner check: the socket sits in a 0700 directory the user owns.
    Ok(tokio::net::UnixStream::connect(path).await?)
}

/// Sends the hello and reads the reply, all within [`HANDSHAKE_TIMEOUT`].
pub async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    hello: &Hello,
) -> Result<DaemonInfo, ConnectError> {
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, exchange(stream, hello)).await {
        Ok(r) => r,
        Err(_) => Err(ConnectError::Timeout),
    }
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    hello: &Hello,
) -> Result<DaemonInfo, ConnectError> {
    let payload = serde_json::to_vec(hello).map_err(|e| ConnectError::Protocol(e.to_string()))?;
    write_frame(stream, FrameKind::Hello, 0, &payload).await?;
    let frame = match read_frame(stream).await {
        Ok(f) => f,
        Err(FrameError::Io(e)) => return Err(e.into()),
        Err(FrameError::Wire(e)) => return Err(ConnectError::Protocol(e.to_string())),
    };
    if frame.header.kind != FrameKind::HelloReply {
        return Err(ConnectError::Protocol(format!(
            "expected a hello reply, got {:?}",
            frame.header.kind
        )));
    }
    // Step one: only the version, so a mismatch is nameable whatever else
    // changed in the message.
    let daemon =
        peek_proto_version(&frame.payload).map_err(|e| ConnectError::Protocol(e.to_string()))?;
    let client = hello.proto_version;
    if daemon != PROTO_VERSION || daemon != client {
        let message = match parse_hello_reply(&frame.payload) {
            Ok(HelloReply::Refused { message, .. }) => message,
            _ => refused_message(daemon, client),
        };
        return Err(ConnectError::VersionMismatch {
            client,
            daemon,
            message,
        });
    }
    match parse_hello_reply(&frame.payload) {
        Ok(HelloReply::Ok {
            build,
            instance_id,
            daemon_id,
            host_name,
            os,
            ..
        }) => Ok(DaemonInfo {
            build,
            instance_id,
            daemon_id,
            host_name,
            os,
        }),
        // Same version on both sides (checked above), so a code names why.
        Ok(HelloReply::Refused {
            code: Some(code), ..
        }) => Err(ConnectError::Refused { code }),
        Ok(HelloReply::Refused {
            proto_version,
            client_proto_version,
            message,
            ..
        }) => Err(ConnectError::VersionMismatch {
            client: client_proto_version,
            daemon: proto_version,
            message,
        }),
        Err(e) => Err(ConnectError::Protocol(e.to_string())),
    }
}
