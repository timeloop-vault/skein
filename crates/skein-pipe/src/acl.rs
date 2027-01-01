//! Who a security descriptor lets in: one walk over its owner and DACL, and
//! the two policies judged from it. Accounts are compared by SID, never by
//! SDDL text, which renders well-known accounts as aliases (`SY`, `LA`, ...).

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows::Win32::Security::Authorization::{ConvertStringSidToSidW, SE_FILE_OBJECT};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, EqualSid,
    GetAce, GetAclInformation, GetSecurityDescriptorControl, GetSecurityDescriptorDacl,
    GetSecurityDescriptorOwner, INHERITED_ACE, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, READ_CONTROL};
use windows::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, ACCESS_DENIED_CALLBACK_ACE_TYPE,
    ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE, ACCESS_DENIED_OBJECT_ACE_TYPE,
};
use windows::core::{BOOL, PCWSTR};

use crate::win::{LocalMem, object_security, token_user, wide};

const SYSTEM_SID: &str = "S-1-5-18";
const ADMINISTRATORS_SID: &str = "S-1-5-32-544";

/// One DACL entry, as far as the policies care.
enum Entry {
    /// A plain allow entry. `sid` points into the walked descriptor.
    Allow { sid: PSID, inherited: bool },
    /// Any kind of deny entry: it only takes access away.
    Deny,
    /// Anything else, such as an object or conditional allow entry.
    Other,
}

/// What the walk reads out of a descriptor. The SIDs point into it.
struct Access {
    /// Null when the descriptor names no owner.
    owner: PSID,
    protected: bool,
    /// `None` when there is no DACL or it is NULL, which lets everyone in.
    dacl: Option<Vec<Entry>>,
}

/// Reads the owner, the DACL protection bit and every DACL entry of `sd`.
///
/// # Safety
/// `sd` must point to a valid security descriptor, which must also outlive
/// every use of the SIDs in the result.
unsafe fn walk(sd: PSECURITY_DESCRIPTOR) -> io::Result<Access> {
    let mut owner = PSID::default();
    let mut defaulted = BOOL::default();
    // SAFETY: `sd` is valid (the caller's contract) and the out pointers are
    // valid.
    unsafe { GetSecurityDescriptorOwner(sd, &raw mut owner, &raw mut defaulted) }?;

    let mut control = 0u16;
    let mut revision = 0u32;
    // SAFETY: as above.
    unsafe { GetSecurityDescriptorControl(sd, &raw mut control, &raw mut revision) }?;

    let mut present = BOOL::default();
    let mut acl: *mut ACL = std::ptr::null_mut();
    // SAFETY: as above; `acl` receives a pointer into `sd`.
    unsafe { GetSecurityDescriptorDacl(sd, &raw mut present, &raw mut acl, &raw mut defaulted) }?;

    let dacl = if present.as_bool() && !acl.is_null() {
        // SAFETY: `acl` is the non-null DACL of the valid descriptor.
        Some(unsafe { entries(acl) }?)
    } else {
        None
    };
    Ok(Access {
        owner,
        protected: control & SE_DACL_PROTECTED.0 != 0,
        dacl,
    })
}

/// Every entry of `acl`, in order.
///
/// # Safety
/// `acl` must point to a valid ACL, which must also outlive every use of the
/// SIDs in the result.
unsafe fn entries(acl: *const ACL) -> io::Result<Vec<Entry>> {
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: `acl` is valid (the caller's contract); `size` is writable and
    // its length is passed with it.
    unsafe {
        GetAclInformation(
            acl,
            (&raw mut size).cast(),
            u32::try_from(size_of::<ACL_SIZE_INFORMATION>()).map_err(io::Error::other)?,
            AclSizeInformation,
        )
    }?;

    (0..size.AceCount)
        .map(|index| {
            let mut ace: *mut c_void = std::ptr::null_mut();
            // SAFETY: `acl` is valid, `index` is below its entry count and
            // `ace` is a valid out pointer.
            unsafe { GetAce(acl, index, &raw mut ace) }?;
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { *ace.cast::<ACE_HEADER>() };
            Ok(match u32::from(header.AceType) {
                ACCESS_ALLOWED_ACE_TYPE => {
                    let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
                    // SAFETY: the type says this is an ACCESS_ALLOWED_ACE,
                    // whose SID starts at `SidStart`. Only its address is
                    // taken.
                    let sid = unsafe { &raw mut (*allowed).SidStart };
                    Entry::Allow {
                        sid: PSID(sid.cast()),
                        inherited: u32::from(header.AceFlags) & INHERITED_ACE.0 != 0,
                    }
                }
                ACCESS_DENIED_ACE_TYPE
                | ACCESS_DENIED_OBJECT_ACE_TYPE
                | ACCESS_DENIED_CALLBACK_ACE_TYPE
                | ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE => Entry::Deny,
                _ => Entry::Other,
            })
        })
        .collect()
}

/// Whether two SIDs name the same account.
///
/// # Safety
/// Each pointer must be null or point to a valid SID.
unsafe fn same_sid(a: PSID, b: PSID) -> bool {
    // SAFETY: both are non-null, hence valid SIDs (the caller's contract).
    !a.0.is_null() && !b.0.is_null() && unsafe { EqualSid(a, b) }.is_ok()
}

/// The owner-only policy: `user` owns `sd`, its DACL is protected, and it has
/// at least one entry, all of them explicit allow entries for `user`.
///
/// # Safety
/// `sd` must point to a valid security descriptor and `user` to a valid SID,
/// both for the whole call.
pub(crate) unsafe fn descriptor_is_owner_only(
    sd: PSECURITY_DESCRIPTOR,
    user: PSID,
) -> io::Result<bool> {
    // SAFETY: `sd` is valid for this call, and `access` does not leave it.
    let access = unsafe { walk(sd) }?;
    // SAFETY: the SIDs come from the walked descriptor and the caller.
    let is_user = |sid| unsafe { same_sid(sid, user) };
    Ok(is_user(access.owner)
        && access.protected
        && access.dacl.is_some_and(|dacl| {
            !dacl.is_empty()
                && dacl.iter().all(|entry| {
                    matches!(entry, Entry::Allow { sid, inherited: false } if is_user(*sid))
                })
        }))
}

/// The SID that the string form `sid` (`S-1-...`) names, freed with the guard.
pub(crate) fn sid_from_string(sid: &str) -> io::Result<LocalMem> {
    let sid = wide(sid);
    let mut out = PSID::default();
    // SAFETY: `sid` is a NUL-terminated wide string that outlives the call;
    // `out` is a valid out pointer, freed by the returned guard.
    unsafe { ConvertStringSidToSidW(PCWSTR(sid.as_ptr()), &raw mut out) }?;
    Ok(LocalMem(out.0))
}

/// The private-folder policy: the owner and every allowed account is `user`,
/// SYSTEM or the Administrators group.
///
/// # Safety
/// `sd` must point to a valid security descriptor and `user` to a valid SID,
/// both for the whole call.
pub(crate) unsafe fn descriptor_is_private(
    sd: PSECURITY_DESCRIPTOR,
    user: PSID,
) -> io::Result<bool> {
    let system = sid_from_string(SYSTEM_SID)?;
    let administrators = sid_from_string(ADMINISTRATORS_SID)?;
    let trusted = [user, PSID(system.0), PSID(administrators.0)];
    // SAFETY: `sd` is valid for this call, and `access` does not leave it.
    let access = unsafe { walk(sd) }?;
    // SAFETY: the SIDs come from the walked descriptor, the caller and the
    // two guards above, all alive here.
    let is_trusted = |sid| trusted.iter().any(|&t| unsafe { same_sid(sid, t) });
    Ok(is_trusted(access.owner)
        && access.dacl.is_some_and(|dacl| {
            dacl.iter().all(|entry| match entry {
                Entry::Allow { sid, .. } => is_trusted(*sid),
                Entry::Deny => true,
                Entry::Other => false,
            })
        }))
}

/// Applies `policy` to the owner and DACL of `file`, for the current user.
fn judge(
    file: &File,
    policy: unsafe fn(PSECURITY_DESCRIPTOR, PSID) -> io::Result<bool>,
) -> io::Result<bool> {
    let (_buf, user) = token_user()?;
    let sec = object_security(file, SE_FILE_OBJECT)?;
    // SAFETY: `sec` keeps the descriptor alive and `_buf` the user's SID.
    unsafe { policy(PSECURITY_DESCRIPTOR(sec.sd.0), user) }
}

/// Whether `path` is owner-only: its owner is the current user and its DACL
/// is protected (inherits nothing) and consists solely of allow ACEs for the
/// current user's SID.
///
/// An extra trustee, a deny ACE, an object ACE, an inherited ACE, an
/// unprotected, empty or NULL DACL and another owner all read as not
/// owner-only.
///
/// # Errors
/// The file could not be opened for reading its security information, or
/// that information could not be read.
pub fn file_is_owner_only(path: &Path) -> io::Result<bool> {
    // Read-only open that shares everything, so it works beside other users
    // of the file; GENERIC_READ includes READ_CONTROL.
    judge(&File::open(path)?, descriptor_is_owner_only)
}

/// Whether the folder at `path` is private to the current user: its owner is
/// the user, SYSTEM or the Administrators group, and every allow ACE names
/// one of those three. ACEs may be inherited and the DACL need not be
/// protected. Deny ACEs are ignored; a NULL DACL is not private.
///
/// # Errors
/// The folder could not be opened for reading its security information, or
/// that information could not be read.
pub fn dir_is_private(path: &Path) -> io::Result<bool> {
    let dir = OpenOptions::new()
        .access_mode(READ_CONTROL.0)
        // Required to open a handle to a directory.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)?;
    judge(&dir, descriptor_is_private)
}
