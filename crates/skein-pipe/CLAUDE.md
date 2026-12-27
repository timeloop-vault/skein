# skein-pipe

Safe functions over the Win32 calls for an owner-only named pipe, skeind's local socket on
Windows (#795). The pipe's ACL is its only authentication. Empty on other OSes, where std
handles the Unix socket permissions.

- The pipe has the user's SID as explicit owner, a protected one-ACE DACL, remote clients
  rejected and a first-instance flag. The client reads the owner back and refuses another's pipe.
- `create_owner_only_file` / `file_is_owner_only` apply the same descriptor to files that hold
  secrets, such as the TLS key (#977).
- `unsafe` is allowed here for the security-descriptor and token calls. Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
