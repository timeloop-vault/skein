# skein-tray

The tray icon helper (#799, D4): its own binary, a `clientKind: tray` client of skeind with no
capabilities. tray-icon on a tao event loop, no Tauri and no webview. Decisions live in the pure
lib modules (`args`, `menu`, `state`, `link`, `launch`, `session`); `shell.rs` + `shell/` is
the thin OS wiring that no test creates.

- MUST NOT depend on skein-daemon or app/src-tauri; only skein-client and skein-proto.
- Six required args, no defaults: `--identifier`, `--data-dir`, `--log-dir`, `--scheme`,
  `--label`, `--app-exe`. "Open Skein" starts exactly that exe, never the OS's pick for the URL
  scheme (#918).
- Exit 0 when the socket closes, 1 when the daemon is unreachable, 2 on bad args.
- The app starts it on every successful connect (#800), except in a build with no scheme. It
  holds `<data_dir>/skein-tray.lock`, so a duplicate exits quietly.
- The accept line (#1208) shows only while the daemon listens or retries, from
  `accept.status` read after each polled status; unknown shows nothing.
- It also polls `devices.list` and sends the "accepts connections" and "new device paired" OS
  notifications (#1210) while no app is connected (`notices`); the app sends them otherwise.
  Keep the texts in step with `app/src/thisComputer/acceptNotices.ts`.
- See `docs/skeind-p2b-design.md`, "Slice 10 as built (#799)".
