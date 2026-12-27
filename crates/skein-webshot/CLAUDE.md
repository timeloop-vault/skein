# skein-webshot

Native PNG of a rectangle of a Tauri webview (#552): WebView2 `Page.captureScreenshot` with a
`clip` on Windows, `WKWebView takeSnapshotWithConfiguration:` on macOS, a `capture` that
errors elsewhere.

- It exists because the design pane preview is a cross-origin iframe whose pixels script cannot
  read. It renders even when the window is covered or minimized; a CSS-hidden element gives a
  blank image.
- The only caller is `app/src-tauri/src/tauri_client.rs` (`TauriWebviewCapture`), behind the
  daemon's `get_design_screenshot`.
- `unsafe` is allowed here for COM and Objective-C calls. Every unsafe block needs a `// SAFETY:` comment
(`undocumented_unsafe_blocks = "deny"`). The crate has its own `[lints]` table, not
`workspace = true`. Only five crates may use `unsafe` (skein-winnotify, skein-webshot,
skein-sysload, skein-procprio, skein-pipe); the rest, and app/src-tauri, keep `forbid`.
