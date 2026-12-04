use std::sync::atomic::{AtomicU32, Ordering};

use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

use super::{create_server, current_user_sid, pipe_dacl_sddl, pipe_owner_is_current_user};

fn unique_name(tag: &str) -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        r"\\.\pipe\skein-pipe-test-{}-{}-{tag}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// The DACL part of an SDDL string (after `D:`), without the owner.
fn dacl_part(sddl: &str) -> &str {
    &sddl[sddl.find("D:").expect("a DACL")..]
}

#[test]
fn current_user_sid_looks_like_a_sid() {
    let sid = current_user_sid().unwrap();
    assert!(sid.starts_with("S-1-5-"), "{sid}");
}

#[tokio::test]
async fn dacl_is_protected_with_one_allow_ace_for_the_user() {
    let name = unique_name("dacl");
    let server = create_server(&name, true).unwrap();
    let sid = current_user_sid().unwrap();
    let sddl = pipe_dacl_sddl(&server).unwrap();
    let dacl = dacl_part(&sddl);

    assert!(dacl.starts_with("D:P"), "{sddl}");
    assert_eq!(dacl.matches('(').count(), 1, "{sddl}");
    let ace = &dacl[dacl.find('(').unwrap()..];
    assert!(ace.starts_with("(A;"), "{sddl}");
    assert!(ace.ends_with(&format!(";{sid})")), "{sddl}");
    for alias in ["WD", "AN", "NU", "AU", "BU"] {
        assert!(!ace.contains(&format!(";{alias})")), "{alias} in {sddl}");
    }
    // The owner is the user, set explicitly.
    assert!(sddl.starts_with(&format!("O:{sid}")), "{sddl}");
    assert!(pipe_owner_is_current_user(&server).unwrap());
}

#[tokio::test]
async fn first_instance_is_exclusive_and_later_instances_share_the_dacl() {
    let name = unique_name("first");
    let first = create_server(&name, true).unwrap();
    assert!(create_server(&name, true).is_err());
    let second = create_server(&name, false).unwrap();
    assert_eq!(
        pipe_dacl_sddl(&first).unwrap(),
        pipe_dacl_sddl(&second).unwrap()
    );
}

#[tokio::test]
async fn client_sees_its_own_user_as_owner() {
    let name = unique_name("client");
    let server = create_server(&name, true).unwrap();
    let client = ClientOptions::new().open(&name).unwrap();
    server.connect().await.unwrap();
    assert!(pipe_owner_is_current_user(&client).unwrap());
}

#[tokio::test]
async fn default_security_pipe_differs_from_ours() {
    let name = unique_name("default");
    let plain = ServerOptions::new().create(&name).unwrap();
    let ours = create_server(&unique_name("ours"), true).unwrap();
    let plain_sddl = pipe_dacl_sddl(&plain).unwrap();
    let ours_sddl = pipe_dacl_sddl(&ours).unwrap();
    // The default DACL grants more than one principal; ours grants one.
    assert_ne!(dacl_part(&plain_sddl), dacl_part(&ours_sddl));
    assert!(
        dacl_part(&plain_sddl).matches('(').count() > 1,
        "{plain_sddl}"
    );
}
