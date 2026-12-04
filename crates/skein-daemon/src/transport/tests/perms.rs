//! Who can open the endpoint (#795, D7: authentication is permissions). A
//! socket others can open is an open door to every harness.

use skein_proto::Reply;
use skein_proto::wire::Endpoint;

#[cfg(unix)]
use super::support::serve_on;
use super::support::{FakeLink, connect, events, info, serve, test_endpoint};
use crate::transport::SocketServer;

fn null_link() -> std::sync::Arc<FakeLink> {
    FakeLink::answering(Ok(Reply::Json(serde_json::Value::Null)))
}

#[cfg(windows)]
mod windows {
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    use super::*;

    const ERROR_PIPE_BUSY: i32 = 231;

    /// Opens one more client handle on the pipe, waiting for the server to
    /// have a free instance (it makes the next one right after an accept).
    async fn open(endpoint: &Endpoint) -> NamedPipeClient {
        let Endpoint::Pipe(name) = endpoint else {
            panic!("not a pipe")
        };
        for _ in 0..500 {
            match ClientOptions::new().open(name) {
                Ok(c) => return c,
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(e) => panic!("open {name}: {e}"),
            }
        }
        panic!("pipe stayed busy")
    }

    /// Owner is the user, DACL is protected and holds exactly one allow ACE,
    /// for the user's SID alone.
    fn assert_owner_only(sddl: &str) {
        let sid = skein_pipe::current_user_sid().unwrap();
        assert!(sddl.starts_with(&format!("O:{sid}")), "owner: {sddl}");
        let dacl = &sddl[sddl.find("D:").expect("a DACL")..];
        assert!(dacl.starts_with("D:P"), "not protected: {sddl}");
        assert_eq!(dacl.matches('(').count(), 1, "more than one ACE: {sddl}");
        let ace = &dacl[dacl.find('(').unwrap()..];
        assert!(ace.starts_with("(A;"), "not an allow ACE: {sddl}");
        assert!(
            ace.ends_with(&format!(";{sid})")),
            "trustee is not the user: {sddl}"
        );
        for alias in ["WD", "AN", "NU", "AU", "BU", "IU", "SY", "BA"] {
            assert!(!ace.contains(&format!(";{alias})")), "{alias} in {sddl}");
        }
    }

    #[tokio::test]
    async fn every_pipe_instance_is_protected_with_one_allow_ace_for_the_current_user() {
        let s = serve(null_link());
        // Each connection consumes an instance, and the server creates the
        // next one separately: all of them must carry the descriptor.
        let mut held = Vec::new();
        let mut sddls = Vec::new();
        for _ in 0..4 {
            let client = open(s.endpoint()).await;
            let sddl = skein_pipe::pipe_dacl_sddl(&client).unwrap();
            assert_owner_only(&sddl);
            assert!(skein_pipe::pipe_owner_is_current_user(&client).unwrap());
            sddls.push(sddl);
            held.push(client);
        }
        assert!(sddls.windows(2).all(|w| w[0] == w[1]), "{sddls:?}");
    }

    #[tokio::test]
    async fn instances_made_after_a_client_has_come_and_gone_are_still_protected() {
        let s = serve(null_link());
        let first = connect(s.endpoint()).await;
        drop(first);
        let second = open(s.endpoint()).await;
        assert_owner_only(&skein_pipe::pipe_dacl_sddl(&second).unwrap());
        let third = open(s.endpoint()).await;
        assert_owner_only(&skein_pipe::pipe_dacl_sddl(&third).unwrap());
    }

    #[tokio::test]
    async fn a_second_server_on_the_same_pipe_name_is_refused_as_another_skeind() {
        let s = serve(null_link());
        let err = SocketServer::bind(s.endpoint(), null_link(), info(), events())
            .err()
            .expect("the pipe is taken");
        assert!(err.to_string().contains("another skeind"), "{err}");
        // The first server is unharmed.
        let client = connect(s.endpoint()).await;
        assert_eq!(client.build(), "build-under-test");
    }

    #[tokio::test]
    async fn a_pipe_with_the_default_security_is_not_what_the_server_makes() {
        // Guards the assertion itself: a pipe made without our descriptor
        // must fail `assert_owner_only`, or the tests above prove nothing.
        let ep = test_endpoint();
        let Endpoint::Pipe(name) = &ep.endpoint else {
            unreachable!()
        };
        let plain = tokio::net::windows::named_pipe::ServerOptions::new()
            .create(name)
            .unwrap();
        let sddl = skein_pipe::pipe_dacl_sddl(&plain).unwrap();
        let verdict = std::panic::catch_unwind(|| assert_owner_only(&sddl));
        assert!(verdict.is_err(), "a default pipe passed: {sddl}");
    }
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::Path;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn socket_path(ep: &Endpoint) -> &Path {
        let Endpoint::Socket(p) = ep else {
            panic!("not a socket")
        };
        p
    }

    #[tokio::test]
    async fn the_run_directory_is_0700_and_the_socket_0600() {
        let s = serve(null_link());
        let sock = socket_path(s.endpoint());
        assert_eq!(mode(sock.parent().unwrap()), 0o700);
        assert_eq!(mode(sock), 0o600);
        // And it serves.
        let _ = connect(s.endpoint()).await;
    }

    #[tokio::test]
    async fn an_existing_run_directory_with_mode_0755_is_tightened_to_0700() {
        let ep = test_endpoint();
        let sock = socket_path(&ep.endpoint).to_owned();
        let run = sock.parent().unwrap();
        fs::DirBuilder::new().mode(0o755).create(run).unwrap();
        fs::set_permissions(run, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(mode(run), 0o755);

        let _server = SocketServer::bind(&ep.endpoint, null_link(), info(), events()).unwrap();
        assert_eq!(mode(run), 0o700);
        assert_eq!(mode(&sock), 0o600);
    }

    #[tokio::test]
    async fn a_socket_outside_a_run_directory_is_refused_and_its_parent_untouched() {
        let dir = tempfile::Builder::new().prefix("sk").tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let ep = Endpoint::Socket(dir.path().join("s.sock"));
        let err = SocketServer::bind(&ep, null_link(), info(), events())
            .err()
            .expect("refused");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
        assert!(err.to_string().contains("`run`"), "{err}");
        assert_eq!(mode(dir.path()), 0o755);
        assert!(!dir.path().join("s.sock").exists());
    }

    #[tokio::test]
    async fn a_stale_socket_file_with_no_listener_is_replaced() {
        let ep = test_endpoint();
        let sock = socket_path(&ep.endpoint).to_owned();
        fs::create_dir_all(sock.parent().unwrap()).unwrap();
        // Bind and drop: the file stays behind with nobody listening.
        drop(std::os::unix::net::UnixListener::bind(&sock).unwrap());
        assert!(sock.exists());

        let s = serve_on(ep, null_link());
        let client = connect(s.endpoint()).await;
        assert_eq!(client.instance_id(), s.events.instance_id());
        assert_eq!(mode(&sock), 0o600);
    }

    #[tokio::test]
    async fn binding_while_another_server_listens_fails_with_addr_in_use() {
        let s = serve(null_link());
        let err = SocketServer::bind(s.endpoint(), null_link(), info(), events())
            .err()
            .expect("the socket is taken");
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse, "{err}");
        // The first server is unharmed, and its socket was not removed.
        let client = connect(s.endpoint()).await;
        assert_eq!(client.build(), "build-under-test");
    }

    #[tokio::test]
    async fn a_regular_file_at_the_socket_path_is_not_removed() {
        let ep = test_endpoint();
        let sock = socket_path(&ep.endpoint).to_owned();
        fs::create_dir_all(sock.parent().unwrap()).unwrap();
        fs::write(&sock, b"precious").unwrap();
        let err = SocketServer::bind(&ep.endpoint, null_link(), info(), events())
            .err()
            .expect("refused");
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{err}");
        assert_eq!(fs::read(&sock).unwrap(), b"precious");
    }
}

#[tokio::test]
async fn binding_an_endpoint_of_the_other_oss_kind_is_an_error() {
    let other = if cfg!(windows) {
        Endpoint::Socket("x/skeind.sock".into())
    } else {
        Endpoint::Pipe(r"\\.\pipe\nope".into())
    };
    let err = SocketServer::bind(&other, null_link(), info(), events())
        .err()
        .expect("refused");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}
