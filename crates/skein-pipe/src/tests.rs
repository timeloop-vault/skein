use std::sync::atomic::{AtomicU32, Ordering};

use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

use super::{
    create_owner_only_file, create_server, current_user_sid, file_is_owner_only, pipe_dacl_sddl,
    pipe_owner_is_current_user,
};
use std::io::{Read, Seek, Write};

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

#[test]
fn a_created_file_is_owner_only_with_exactly_the_expected_sddl() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.pem");
    let mut file = create_owner_only_file(&path).unwrap();
    // The handle is read-write: what is written reads back.
    file.write_all(b"secret").unwrap();
    file.rewind().unwrap();
    let mut back = String::new();
    file.read_to_string(&mut back).unwrap();
    assert_eq!(back, "secret");
    drop(file);

    assert!(file_is_owner_only(&path).unwrap());
    let sid = current_user_sid().unwrap();
    let sddl = {
        let f = std::fs::File::open(&path).unwrap();
        pipe_dacl_sddl(&f).unwrap()
    };
    assert_eq!(sddl, format!("O:{sid}D:P(A;;FA;;;{sid})"));
}

#[test]
fn creating_over_an_existing_file_fails_and_leaves_it_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.pem");
    std::fs::write(&path, "original").unwrap();
    let err = create_owner_only_file(&path).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");

    let again = dir.path().join("again.pem");
    drop(create_owner_only_file(&again).unwrap());
    assert_eq!(
        create_owner_only_file(&again).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
}

#[test]
fn an_ordinary_file_is_not_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.pem");
    std::fs::File::create(&path).unwrap();
    // It inherits the directory's ACL (several principals, not protected).
    assert!(!file_is_owner_only(&path).unwrap());
}

#[test]
fn a_renamed_owner_only_file_stays_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.tmp");
    let to = dir.path().join("a.pem");
    drop(create_owner_only_file(&from).unwrap());
    std::fs::rename(&from, &to).unwrap();
    assert!(file_is_owner_only(&to).unwrap());
}

#[test]
fn the_owner_only_shape_check_rejects_every_other_shape() {
    use super::win::sddl_is_owner_only as check;
    let sid = "S-1-5-21-1-2-3-1001";
    assert!(check(&format!("O:{sid}D:P(A;;FA;;;{sid})"), sid));
    assert!(!check(&format!("O:{sid}D:(A;;FA;;;{sid})"), sid));
    assert!(!check(&format!("O:{sid}D:PAI(A;;FA;;;{sid})"), sid));
    assert!(!check(
        &format!("O:{sid}D:P(A;;FA;;;{sid})(A;;FA;;;SY)"),
        sid
    ));
    assert!(!check(&format!("O:{sid}D:P(D;;FA;;;{sid})"), sid));
    assert!(!check(&format!("O:{sid}D:P(A;;FA;;;WD)"), sid));
    assert!(!check(&format!("O:BAD:P(A;;FA;;;{sid})"), sid));
    assert!(!check(&format!("O:{sid}D:P"), sid));
}
