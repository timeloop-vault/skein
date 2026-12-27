# skein-winnotify

Windows-only OS toasts and COM click activation for an unpackaged app (#155): AUMID
registration, an `INotificationActivationCallback` so Action Center and cold-start clicks work,
and foreground-window recovery. Also the user `PATH` registry read and write (#397). On other
OSes only the pure `clsid` and `launch` parsing compile, so they are tested everywhere.

- `is_foreground_window` is the app's first focus read, because tao's `is_focused` reads false
  at a focused startup on Windows (#1091).
- `unsafe` is allowed here for WinRT, Win32 and COM calls. Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
