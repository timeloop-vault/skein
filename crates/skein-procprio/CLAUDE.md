# skein-procprio

Two things for an already-spawned harness child, by pid: lower its CPU priority and kill its
whole process tree.

- Priority: `BELOW_NORMAL` on Windows, nice 10 on unix; never raises. cargo and rustc builds run
  by harnesses inherit the class and otherwise starve Skein's WebView2.
- Tree (`tree.rs`, #190): a Windows job object with kill-on-close, a unix process-group signal.
  Both calls run after spawn, so anything the child starts first escapes. The other limits are
  in the `tree.rs` module doc; read it before changing the kill order.
- `unsafe` is allowed here (Windows only; unix uses rustix). Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
