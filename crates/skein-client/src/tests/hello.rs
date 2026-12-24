//! How a refused hello is reported.

use skein_proto::PROTO_VERSION;
use skein_proto::wire::{ClientKind, FrameKind, Hello, HelloReply};

use crate::ConnectError;
use crate::connect::handshake;
use crate::frame_io::{read_frame, write_frame};

/// The error of a hello answered with a refusal of this version and code.
async fn refused(daemon_version: u32, code: Option<&str>) -> ConnectError {
    let (mut client, mut daemon) = tokio::io::duplex(1 << 16);
    let hello = Hello::new(ClientKind::Tray, Vec::new());
    let reply = HelloReply::Refused {
        proto_version: daemon_version,
        client_proto_version: PROTO_VERSION,
        message: "their words".into(),
        code: code.map(str::to_owned),
    };
    let answer = async {
        read_frame(&mut daemon).await.expect("hello");
        let payload = serde_json::to_vec(&reply).expect("reply");
        write_frame(&mut daemon, FrameKind::HelloReply, 0, &payload)
            .await
            .expect("write");
    };
    let (result, ()) = tokio::join!(handshake(&mut client, &hello), answer);
    result.expect_err("the hello succeeded")
}

#[tokio::test]
async fn a_code_at_the_same_version_is_a_refusal() {
    for want in ["self_link", "wrong_daemon", "peer_scope", "from_the_future"] {
        let err = refused(PROTO_VERSION, Some(want)).await;
        assert!(
            matches!(&err, ConnectError::Refused { code } if code == want),
            "{err:?}"
        );
        assert!(!err.to_string().contains("their words"));
    }
}

#[tokio::test]
async fn the_code_is_printed_escaped() {
    let err = refused(PROTO_VERSION, Some("a\n\u{1b}[2J")).await;
    let text = err.to_string();
    assert!(!text.contains(char::is_control), "{text:?}");
}

#[tokio::test]
async fn no_code_stays_a_version_mismatch() {
    let err = refused(PROTO_VERSION, None).await;
    assert!(
        matches!(err, ConnectError::VersionMismatch { .. }),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_differing_version_wins_over_a_code() {
    let err = refused(PROTO_VERSION + 1, Some("self_link")).await;
    assert!(
        matches!(err, ConnectError::VersionMismatch { daemon, .. } if daemon == PROTO_VERSION + 1),
        "{err:?}"
    );
}
