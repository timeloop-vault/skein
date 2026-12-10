//! The current user's `PATH` (`HKCU\Environment`, value `Path`) and the
//! `WM_SETTINGCHANGE` broadcast that makes Explorer and new terminals
//! notice a change (#397). The raw string is read and written as
//! stored: `%VAR%` references are never expanded.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::error::Result;
use crate::registry::{OwnedKey, reg_sz_bytes, win32_result};

/// The user's PATH as stored, with whether it is `REG_EXPAND_SZ`
/// (true) or `REG_SZ`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserPath {
    pub value: String,
    pub expand: bool,
}

/// Decode a registry string buffer (UTF-16LE) to a `String`: drops
/// every trailing NUL (a stored value may lack one, or carry several)
/// and ignores a dangling odd byte.
fn decode_reg_string(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

fn open_environment(
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<Option<OwnedKey>> {
    let subkey = HSTRING::from("Environment");
    let mut hkey = HKEY::default();
    // SAFETY: `subkey` is a live `HSTRING` for the call; `hkey` is a
    // valid out-parameter initialized by the API on success.
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, None, access, &raw mut hkey) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    win32_result(status)?;
    Ok(Some(OwnedKey(hkey)))
}

/// Read the user's `Path` without expanding variables.
///
/// # Errors
/// Returns an error if the registry cannot be opened or read, or the
/// value is not a string. `Ok(None)` means the key or value is absent.
pub fn read_user_path() -> Result<Option<UserPath>> {
    let Some(key) = open_environment(KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    let name = HSTRING::from("Path");
    let mut buf: Vec<u8> = vec![0; 1024];
    loop {
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `key` is an open key; `name` outlives the call;
        // `kind` and `size` are valid out-parameters; `buf` is a live
        // buffer of exactly `size` bytes. RegQueryValueExW (unlike
        // RegGetValueW's default) never expands REG_EXPAND_SZ.
        let status = unsafe {
            RegQueryValueExW(
                key.handle(),
                &name,
                None,
                Some(&raw mut kind),
                Some(buf.as_mut_ptr()),
                Some(&raw mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status == ERROR_MORE_DATA {
            // `size` holds the needed length; grow with headroom in
            // case the value changes between calls.
            let needed = usize::try_from(size).unwrap_or(0);
            buf = vec![0; needed.max(buf.len()) * 2];
            continue;
        }
        win32_result(status)?;
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            // Not a string at all: refuse, so nobody writes over it.
            return Err(crate::error::Error::Registry(
                "HKCU\\Environment\\Path is not a string value; leaving it alone".to_owned(),
            ));
        }
        let len = usize::try_from(size).unwrap_or(0).min(buf.len());
        return Ok(Some(UserPath {
            value: decode_reg_string(&buf[..len]),
            expand: kind == REG_EXPAND_SZ,
        }));
    }
}

/// Write `Path` back with the given type; variables are never expanded.
///
/// # Errors
/// Returns an error if the registry cannot be opened or written.
pub fn write_user_path(path: &UserPath) -> Result<()> {
    let key = open_environment(KEY_SET_VALUE)?
        .ok_or_else(|| windows::core::Error::from(ERROR_FILE_NOT_FOUND.to_hresult()))?;
    let name = HSTRING::from("Path");
    let bytes = reg_sz_bytes(&path.value);
    let kind = if path.expand { REG_EXPAND_SZ } else { REG_SZ };
    // SAFETY: `key` is an open, writable key; `name` and `bytes`
    // outlive the call; `bytes` is a NUL-terminated UTF-16LE buffer.
    let status = unsafe { RegSetValueExW(key.handle(), &name, None, kind, Some(&bytes)) };
    win32_result(status)
}

/// Broadcast `WM_SETTINGCHANGE` ("Environment") to all top-level
/// windows, 5 s timeout, skipping hung ones. Best effort; returns
/// whether the broadcast call itself succeeded.
pub fn broadcast_environment_change() -> bool {
    let param = w!("Environment");
    // SAFETY: `param` is a static NUL-terminated wide string that
    // outlives the call; the broadcast is synchronous (with timeout),
    // so receivers read it before this returns.
    let result = unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(PCWSTR::as_ptr(&param) as isize),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        )
    };
    result.0 != 0
}

#[cfg(test)]
mod tests {
    use super::decode_reg_string;

    fn wide(s: &str, nuls: usize) -> Vec<u8> {
        s.encode_utf16()
            .chain(std::iter::repeat_n(0u16, nuls))
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    #[test]
    fn decodes_with_and_without_trailing_nul() {
        assert_eq!(
            decode_reg_string(&wide("%USERPROFILE%\\bin;C:\\å", 1)),
            "%USERPROFILE%\\bin;C:\\å"
        );
        assert_eq!(decode_reg_string(&wide("abc", 0)), "abc");
        assert_eq!(decode_reg_string(&wide("abc", 3)), "abc");
        assert_eq!(decode_reg_string(&[]), "");
    }

    #[test]
    fn ignores_dangling_byte() {
        let mut b = wide("ab", 1);
        b.push(0x41);
        assert_eq!(decode_reg_string(&b), "ab");
    }
}
