# skein-pipe

Safe functions over the Win32 calls for an owner-only named pipe, skeind's local socket on
Windows (#795). The pipe's ACL is its only authentication. Empty on other OSes, where std
handles the Unix socket permissions.

- The pipe has the user's SID as explicit owner, a protected one-ACE DACL, remote clients
  rejected and a first-instance flag. The client reads the owner back and refuses another's pipe.
- `create_owner_only_file` applies the same descriptor to files that hold secrets, such as the
  TLS key (#977). `file_is_owner_only` checks it: user as owner, protected DACL, only allow
  entries for the user, none inherited.
- `dir_is_private` accepts the user, SYSTEM and Administrators as owner and as allow entries,
  inherited or not; deny entries are ignored, a NULL DACL fails. The default `%APPDATA%` ACL passes.
- Accounts are compared by SID (`EqualSid`), never by rendered SDDL text: Windows writes
  well-known accounts as aliases (`SY`, `LS`, `NS`, `LA`, `BA`), and the DACL flags vary (`PAI`).
- `unsafe` is allowed here for the security-descriptor and token calls. Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
