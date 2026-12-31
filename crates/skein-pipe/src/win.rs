//! Token, SID and security-descriptor calls, and the creation of the pipe
//! and of owner-only files. `acl` judges who a descriptor lets in.

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT, SE_OBJECT_TYPE,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
    FILE_SHARE_MODE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// Frees a `LocalAlloc`-family allocation on drop, on every path.
pub(crate) struct LocalMem(pub(crate) *mut c_void);

impl Drop for LocalMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a Win32 call documented to
            // allocate with LocalAlloc and to require LocalFree, and it
            // is freed exactly once, here.
            unsafe {
                LocalFree(Some(HLOCAL(self.0)));
            }
        }
    }
}

/// Closes a handle on drop.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module, is owned solely by
        // this value and is closed exactly once.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copies a `LocalAlloc`ed wide string into a `String` and frees it.
fn take_pwstr(p: PWSTR) -> io::Result<String> {
    let _guard = LocalMem(p.0.cast());
    // SAFETY: `p` was just filled in by a successful Win32 call, so it is a
    // valid NUL-terminated wide string until the guard frees it.
    unsafe { p.to_string() }.map_err(io::Error::other)
}

/// The current user's token-user record, in a buffer the caller keeps
/// alive; the returned `PSID` points into it.
pub(crate) fn token_user() -> io::Result<(Vec<u64>, PSID)> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess is a pseudo-handle needing no close;
    // `token` is a valid out pointer.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(io::Error::from)?;
    let token = OwnedHandle(token);

    let mut needed = 0u32;
    // SAFETY: the size query passes no buffer; `needed` is a valid out
    // pointer. It is expected to fail with insufficient buffer, which the
    // size check below covers.
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &raw mut needed) };
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    // u64 elements keep the buffer 8-byte aligned for TOKEN_USER.
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: `buf` is at least `needed` bytes and writable; `needed` is a
    // valid out pointer.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
    }
    .map_err(io::Error::from)?;
    // SAFETY: the call succeeded, so the buffer starts with a TOKEN_USER
    // whose SID points into the same buffer.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    Ok((buf, sid))
}

fn sid_to_string(sid: PSID) -> io::Result<String> {
    let mut out = PWSTR::null();
    // SAFETY: `sid` is a valid SID kept alive by the caller; `out` is a
    // valid out pointer that take_pwstr frees.
    unsafe { ConvertSidToStringSidW(sid, &raw mut out) }.map_err(io::Error::from)?;
    take_pwstr(out)
}

/// The current user's SID as a string (`S-1-5-...`), read from the
/// process token.
///
/// # Errors
/// The token or SID conversion call failed.
pub fn current_user_sid() -> io::Result<String> {
    let (_buf, sid) = token_user()?;
    sid_to_string(sid)
}

/// Creates one instance of the named pipe `name` (for example
/// `\\.\pipe\skein`): byte mode, duplex, remote clients rejected, and a
/// security descriptor that names the current user as owner and carries a
/// PROTECTED DACL with exactly one ACE, full access for the current user's
/// SID taken from the process token. No default DACL, no "owner rights"
/// alias, no group or Everyone entry, so no other account can open it.
///
/// `first_instance` sets `FILE_FLAG_FIRST_PIPE_INSTANCE`: creation fails if
/// a pipe of that name already exists, which stops a squatter's pipe being
/// adopted as the daemon's own. Pass `false` for later instances.
///
/// The owner is set explicitly to the user's SID (not left to Windows)
/// because an elevated administrator's token can make the Administrators
/// group the default owner, which would fail the client-side
/// [`pipe_owner_is_current_user`] check.
///
/// Must be called inside a tokio runtime, as tokio requires.
///
/// # Errors
/// The SID or descriptor could not be built, or the pipe could not be
/// created (for example `first_instance` and the name already exists).
pub fn create_server(name: &str, first_instance: bool) -> io::Result<NamedPipeServer> {
    let mut owner_only = OwnerOnly::new()?;
    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(first_instance)
        .reject_remote_clients(true);
    // SAFETY: the attributes are valid and their descriptor stays allocated
    // (owned by `owner_only`) until after the call; CreateNamedPipe copies it.
    unsafe { options.create_with_security_attributes_raw(name, owner_only.as_raw()) }
}

/// The security descriptor that `sddl` describes, freed with the guard.
pub(crate) fn descriptor_from_sddl(sddl: &str) -> io::Result<LocalMem> {
    let sddl = wide(sddl);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sddl` is a NUL-terminated wide string that outlives the
    // call; `sd` is a valid out pointer, freed by the returned guard.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &raw mut sd,
            None,
        )
    }
    .map_err(io::Error::from)?;
    Ok(LocalMem(sd.0))
}

/// A security descriptor naming the current user as owner with a PROTECTED
/// DACL holding exactly one ACE: full access for that SID. The descriptor is
/// freed on drop, so it must outlive every call that reads the attributes.
struct OwnerOnly {
    attrs: SECURITY_ATTRIBUTES,
    _sd: LocalMem,
}

impl OwnerOnly {
    fn new() -> io::Result<Self> {
        let sid = current_user_sid()?;
        let sd = descriptor_from_sddl(&format!("O:{sid}D:P(A;;GA;;;{sid})"))?;

        Ok(Self {
            attrs: SECURITY_ATTRIBUTES {
                nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>())
                    .map_err(io::Error::other)?,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            },
            _sd: sd,
        })
    }

    /// The attributes as the raw pointer the Win32 calls take; valid while
    /// `self` lives.
    fn as_raw(&mut self) -> *mut c_void {
        (&raw mut self.attrs).cast()
    }
}

/// Creates a NEW file at `path`, readable and writable by this handle only
/// (no sharing), whose owner is the current user and whose DACL is protected
/// with a single full-access ACE for that user's SID. The restriction is part
/// of the creation call, so the file never exists with a wider ACL, not even
/// briefly. Fails if `path` already exists (`CREATE_NEW`); never truncates or
/// reuses a file.
///
/// # Errors
/// The descriptor could not be built, or the file could not be created (for
/// example it already exists).
pub fn create_owner_only_file(path: &Path) -> io::Result<File> {
    let mut owner_only = OwnerOnly::new()?;
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide_path` is a NUL-terminated wide string that outlives the
    // call; the attributes are valid and their descriptor lives in
    // `owner_only` until after the call (CreateFileW copies it).
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide_path.as_ptr()),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_MODE(0),
            Some(
                owner_only
                    .as_raw()
                    .cast_const()
                    .cast::<SECURITY_ATTRIBUTES>(),
            ),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    // The OS error, not the HRESULT-wrapped one, so callers get a real
    // `ErrorKind` (`AlreadyExists` for CREATE_NEW on an existing file).
    .map_err(|_| io::Error::last_os_error())?;
    // SAFETY: the handle was just returned by a successful CreateFileW and
    // nothing else owns it; the File takes over closing it.
    Ok(unsafe { File::from_raw_handle(handle.0) })
}

/// The security information of a kernel object: its owner SID and its DACL,
/// held in the descriptor `GetSecurityInfo` allocated.
pub(crate) struct ObjectSecurity {
    pub(crate) sd: LocalMem,
    owner: PSID,
}

pub(crate) fn object_security(
    handle: &impl AsRawHandle,
    kind: SE_OBJECT_TYPE,
) -> io::Result<ObjectSecurity> {
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the raw handle is valid for the borrow; the out pointers are
    // valid; on success `sd` is LocalAlloc'ed and `owner` points into it.
    let status = unsafe {
        GetSecurityInfo(
            HANDLE(handle.as_raw_handle()),
            kind,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut sd),
        )
    };
    let guard = LocalMem(sd.0);
    status.ok().map_err(io::Error::from)?;
    Ok(ObjectSecurity { sd: guard, owner })
}

/// The pipe's owner and DACL as an SDDL string, for example
/// `O:S-1-5-21-...D:P(A;;FA;;;S-1-5-21-...)`. For tests and diagnostics.
///
/// # Errors
/// The handle's security information could not be read or converted.
pub fn pipe_dacl_sddl(handle: &impl AsRawHandle) -> io::Result<String> {
    let sec = object_security(handle, SE_KERNEL_OBJECT)?;
    // SAFETY: `sec` keeps its descriptor alive for the call.
    unsafe { sddl_of(PSECURITY_DESCRIPTOR(sec.sd.0)) }
}

/// The owner and DACL of `sd` as an SDDL string.
///
/// # Safety
/// `sd` must point to a valid security descriptor for the whole call.
pub(crate) unsafe fn sddl_of(sd: PSECURITY_DESCRIPTOR) -> io::Result<String> {
    let mut out = PWSTR::null();
    // SAFETY: `sd` is a valid descriptor (the caller's contract); `out` is
    // a valid out pointer that take_pwstr frees.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION,
            &raw mut out,
            None,
        )
    }
    .map_err(io::Error::from)?;
    take_pwstr(out)
}

/// Whether the pipe object's owner SID equals the current user's SID. A
/// client calls this after opening a pipe so a squatter's pipe is refused.
///
/// [`create_server`] sets the owner explicitly, so the check holds for the
/// daemon's own pipes even when it runs elevated (where Windows may
/// otherwise default the owner to the Administrators group). A pipe made
/// by another daemon instance under a different account, or by an elevated
/// process that did not set the owner, reads `false`.
///
/// # Errors
/// The token or the handle's security information could not be read.
pub fn pipe_owner_is_current_user(handle: &impl AsRawHandle) -> io::Result<bool> {
    let (_buf, user) = token_user()?;
    let sec = object_security(handle, SE_KERNEL_OBJECT)?;
    if sec.owner.0.is_null() {
        return Ok(false);
    }
    // SAFETY: both SIDs are valid and alive for the call.
    Ok(unsafe { EqualSid(user, sec.owner) }.is_ok())
}
