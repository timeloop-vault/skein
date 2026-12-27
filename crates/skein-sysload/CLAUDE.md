# skein-sysload

System CPU % and the system drive's disk busy % and queue length, sampled on a background
thread at the interval the caller passes (the app uses 1 Hz). Feeds the perf summary line and
the perf stall warnings (#639).

- Windows PDH with English counter names (`PdhAddEnglishCounterW`), so it is locale-independent.
  On other OSes, or if PDH setup fails, it yields `None`; no thread on other OSes.
- `unsafe` is allowed here because PDH is raw FFI. Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
