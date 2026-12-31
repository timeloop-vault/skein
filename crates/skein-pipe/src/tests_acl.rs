//! The two descriptor policies, judged for accounts the test process is not,
//! and `dir_is_private` on real folders.

use std::path::Path;

use windows::Win32::Security::{PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::core::PCWSTR;

use super::acl::{descriptor_is_owner_only, descriptor_is_private, sid_from_string};
use super::win::{descriptor_from_sddl, sddl_of, wide};
use super::{current_user_sid, dir_is_private};

/// A made-up account for the cases that need no real one.
const USER: &str = "S-1-5-21-1-2-3-1001";

type Policy = unsafe fn(PSECURITY_DESCRIPTOR, PSID) -> std::io::Result<bool>;

fn judge(policy: Policy, sddl: &str, user: &str) -> bool {
    let sd = descriptor_from_sddl(sddl).unwrap();
    let user = sid_from_string(user).unwrap();
    // SAFETY: both guards keep their pointers valid for the call.
    unsafe { policy(PSECURITY_DESCRIPTOR(sd.0), PSID(user.0)) }.unwrap()
}

fn owner_only(sddl: &str, user: &str) -> bool {
    judge(descriptor_is_owner_only, sddl, user)
}

fn private(sddl: &str) -> bool {
    judge(descriptor_is_private, sddl, USER)
}

/// Owner-only for `sid`, although Windows renders the account as `alias`, so
/// a comparison of SDDL text with the SID refuses it.
fn assert_aliased_account_is_owner_only(sid: &str, alias: &str) {
    let sddl = format!("O:{sid}D:P(A;;FA;;;{sid})");
    let sd = descriptor_from_sddl(&sddl).unwrap();
    // SAFETY: the guard keeps the descriptor valid for the call.
    let rendered = unsafe { sddl_of(PSECURITY_DESCRIPTOR(sd.0)) }.unwrap();
    assert_eq!(rendered, format!("O:{alias}D:P(A;;FA;;;{alias})"));
    assert!(owner_only(&sddl, sid), "{rendered}");
}

#[test]
fn system_is_owner_only_although_rendered_as_an_alias() {
    assert_aliased_account_is_owner_only("S-1-5-18", "SY");
}

#[test]
fn local_service_is_owner_only_although_rendered_as_an_alias() {
    assert_aliased_account_is_owner_only("S-1-5-19", "LS");
}

#[test]
fn network_service_is_owner_only_although_rendered_as_an_alias() {
    assert_aliased_account_is_owner_only("S-1-5-20", "NS");
}

#[test]
fn builtin_administrator_is_owner_only_although_rendered_as_an_alias() {
    // Only a local account's SID prefix is the machine's. A domain logon sets
    // USERDNSDOMAIN; USERDOMAIN is no guide, being WORKGROUP over ssh.
    if std::env::var_os("USERDNSDOMAIN").is_some() {
        eprintln!("skipped: a domain account");
        return;
    }
    let sid = current_user_sid().unwrap();
    let (machine, _rid) = sid.rsplit_once('-').unwrap();
    assert_aliased_account_is_owner_only(&format!("{machine}-500"), "LA");
}

#[test]
fn a_protected_auto_inherited_dacl_for_the_user_is_owner_only() {
    // What `icacls /inheritance:r /grant:r` leaves behind.
    assert!(owner_only(&format!("O:{USER}D:PAI(A;;FA;;;{USER})"), USER));
}

#[test]
fn an_extra_allow_entry_is_not_owner_only() {
    for other in ["WD", "SY"] {
        let sddl = format!("O:{USER}D:P(A;;FA;;;{USER})(A;;FA;;;{other})");
        assert!(!owner_only(&sddl, USER), "{sddl}");
    }
    assert!(!owner_only(&format!("O:{USER}D:P(A;;FA;;;WD)"), USER));
}

#[test]
fn a_deny_entry_is_not_owner_only() {
    let sddl = format!("O:{USER}D:P(D;;FA;;;{USER})");
    assert!(!owner_only(&sddl, USER));
    let sddl = format!("O:{USER}D:P(D;;0x2;;;BU)(A;;FA;;;{USER})");
    assert!(!owner_only(&sddl, USER));
}

#[test]
fn an_inherited_entry_is_not_owner_only() {
    assert!(!owner_only(&format!("O:{USER}D:P(A;ID;FA;;;{USER})"), USER));
}

#[test]
fn an_unprotected_dacl_is_not_owner_only() {
    assert!(!owner_only(&format!("O:{USER}D:(A;;FA;;;{USER})"), USER));
}

#[test]
fn another_owner_is_not_owner_only() {
    assert!(!owner_only(&format!("O:BAD:P(A;;FA;;;{USER})"), USER));
    assert!(!owner_only(&format!("D:P(A;;FA;;;{USER})"), USER));
}

#[test]
fn an_empty_or_null_dacl_is_not_owner_only() {
    assert!(!owner_only(&format!("O:{USER}D:P"), USER));
    assert!(!owner_only(&format!("O:{USER}D:"), USER));
    assert!(!owner_only(&format!("O:{USER}D:PNO_ACCESS_CONTROL"), USER));
    assert!(!owner_only(&format!("O:{USER}"), USER));
}

#[test]
fn the_default_appdata_shape_is_private() {
    assert!(private(&format!(
        "O:{USER}G:{USER}D:(A;OICIID;FA;;;SY)(A;OICIID;FA;;;BA)(A;OICIID;FA;;;{USER})"
    )));
}

#[test]
fn the_profile_shape_with_a_capability_sid_is_not_private() {
    let capability = "S-1-15-3-65536-599108337-2355189375-1353122160-3480128286-\
                      3345335107-485756383-4087318168-230526575";
    assert!(!private(&format!(
        "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{USER})(A;;0x100020;;;{capability})"
    )));
}

#[test]
fn a_foreign_owner_or_a_null_dacl_is_not_private() {
    assert!(private(&format!("O:SYD:(A;;FA;;;{USER})")));
    assert!(!private(&format!("O:BUD:(A;;FA;;;{USER})")));
    assert!(!private(&format!("O:{USER}D:NO_ACCESS_CONTROL")));
    assert!(!private(&format!("O:{USER}")));
}

/// Creates the folder `path` with the protected DACL `aces`, owned by the
/// current user.
fn create_dir_with(path: &Path, aces: &str) {
    let sid = current_user_sid().unwrap();
    let sd = descriptor_from_sddl(&format!("O:{sid}D:P{aces}")).unwrap();
    let attrs = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap(),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };
    let path = wide(path.to_str().unwrap());
    // SAFETY: the path is NUL-terminated, and it, the attributes and their
    // descriptor outlive the call.
    unsafe { CreateDirectoryW(PCWSTR(path.as_ptr()), Some(&raw const attrs)) }.unwrap();
}

/// The three principals a private folder may name, with full access.
fn trusted_aces() -> String {
    let sid = current_user_sid().unwrap();
    format!("(A;;FA;;;{sid})(A;;FA;;;SY)(A;;FA;;;BA)")
}

#[test]
fn a_fresh_temp_folder_is_private() {
    let dir = tempfile::tempdir().unwrap();
    assert!(dir_is_private(dir.path()).unwrap());
}

#[test]
fn a_folder_open_to_everyone_or_users_is_not_private() {
    let dir = tempfile::tempdir().unwrap();
    let control = dir.path().join("control");
    create_dir_with(&control, &trusted_aces());
    assert!(dir_is_private(&control).unwrap());

    for (name, extra) in [("everyone", "(A;;FA;;;WD)"), ("users", "(A;;FR;;;BU)")] {
        let path = dir.path().join(name);
        create_dir_with(&path, &format!("{}{extra}", trusted_aces()));
        assert!(!dir_is_private(&path).unwrap(), "{name}");
    }
}

#[test]
fn a_folder_with_a_deny_entry_is_still_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("denied");
    create_dir_with(&path, &format!("(D;;0x2;;;BU){}", trusted_aces()));
    assert!(dir_is_private(&path).unwrap());
}
