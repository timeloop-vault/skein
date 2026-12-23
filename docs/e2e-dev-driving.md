# Driving a dev Skein from an agent (Windows)

Re-verified 2026-12-07 on Windows against the detached dev setup
(#800): app, skeind and tray up, CDP, logs. The agent-API-from-a-shell-
harness step (section 3) was not re-run.

## 1. Isolate the instance

- Single-instance forwards a second launch to the running Skein and
  exits, so a second app on an identifier already in use never starts.
- Two Skeins on one `skein.db` each hold their own room store and
  overwrite each other's rows without seeing the other's changes.
- Dev's vite port 1420 is `strictPort` and may belong to another
  worktree.
- Since #800 the app does not embed the daemon: it starts `skeind` and
  `skein-tray` as detached processes (`skeind-dev.exe`,
  `skein-tray-dev.exe`). Their parent PID is the app's, but they are not
  in its job (Windows: no-breakaway flags and a new process group; Unix:
  their own process group), so they survive the app: stopping the app
  does not stop them.

So run an isolated profile. In a fresh worktree run `npm ci` in `app/`
first (`node_modules` is missing there). Then, from `app/` in PowerShell:

    npm run tauri:dev '--' --config <scratch>\e2e.conf.json

- Quote the `--`. In Windows PowerShell `npm` resolves to the
  `npm.ps1` shim, and with a bare `--` both it and `--config` are
  lost before `tauri dev` sees them: the override is silently dropped
  and the default dev profile starts. `npm.cmd run tauri:dev -- --config …`
  and `cmd /c "npm run tauri:dev -- --config …"` also work;
  `npm run tauri:dev --% -- --config …` does not.
- From Git Bash or cmd the bare `--` is fine.

The override file is **untracked**, kept in a scratch dir, never
committed. The window object is copied from `app/src-tauri/tauri.conf.json`:

    {
      "productName": "Skein (e2e)",
      "identifier": "com.timeloop-vault.skein.e2e",
      "build": {
        "beforeDevCommand": "node scripts/build-sidecars.mjs dev && npm run dev -- --port 1421",
        "devUrl": "http://localhost:1421"
      },
      "bundle": {
        "externalBin": ["binaries/skeind-dev", "binaries/skein-tray-dev"]
      },
      "app": {
        "windows": [{
          "label": "main", "title": "Skein", "width": 1320, "height": 820,
          "minWidth": 900, "minHeight": 600, "decorations": true,
          "titleBarStyle": "Overlay", "hiddenTitle": true,
          "resizable": true, "center": true, "visible": true,
          "dragDropEnabled": true,
          "additionalBrowserArgs": "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port=9223"
        }]
      },
      "plugins": { "deep-link": { "desktop": { "schemes": ["skein-e2e"] } } }
    }

- `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` does **not** work: wry sets
  the args itself. Use `additionalBrowserArgs`.
- `additionalBrowserArgs` replaces Tauri's defaults, hence the copied
  `--disable-features`.
- `beforeDevCommand` runs from `app/`, like the base config's identical
  command, so `scripts/build-sidecars.mjs` resolves. It builds `skeind`
  and `skein-tray` (`cargo build -p skeind -p skein-tray`) and copies
  them to `app/src-tauri/binaries/`; without it the app cannot find the
  helpers named in `externalBin` and the daemon state is `failed`. The
  first launch compiles them, so it is slow.
- The `--config` file overrides `tauri.conf.json`; the window array is
  replaced, not patched, so it must be complete.

### What the e2e app starts

The app starts its own helpers from beside its exe, detached, with the
e2e identifier, so they share nothing with the daily driver:

- `skeind-dev.exe` with `--identifier com.timeloop-vault.skein.e2e` and
  the e2e data dir, so its own `skeind.lock`, socket and `skein.db`. It
  writes its PID to `<data_dir>\skeind.pid`. It also gets
  `--link-scheme skein-e2e`, the scheme of its room links. On start it also starts
  every open room's harnesses that want to run, with no window needed.
- `skein-tray-dev.exe`, because the e2e config sets the deep-link
  scheme `skein-e2e` (a build without a scheme starts no tray). It
  writes no PID file; it holds `<data_dir>\skein-tray.lock` and exits
  by itself when skeind's socket closes.
- Logs: skeind writes `skeind.log.*` and the tray its own log into the
  e2e log dir, `%LOCALAPPDATA%\com.timeloop-vault.skein.e2e\logs`; the
  app's `skein.log.*` is there too. Data dir: `%APPDATA%\com.timeloop-vault.skein.e2e`.
- Terminals always follow the daemon's frames; there is no mode to set.

What to try:

- Each kind: Claude Code, a plain shell, opencode, Hermes.
- Resize by the window and by the splitter.
- Switch room and harness tabs and come back.
- Command palette -> "Redraw terminal" (listed for the active harness
  once its terminal has mounted).
- Exit a harness, then Enter for the post-exit shell.
- Font size with Alt+= / Alt+-.
- Quit and relaunch the app: skeind keeps running and the harnesses
  with it, and the app re-adopts it.

Design and rules: `docs/skeind-terminal-design.md`, "T-3 as built",
"T-5 as built", "T-4 as built" and "T-6 as built".

## 2. Drive the UI over CDP

- Targets are listed at `http://127.0.0.1:9223/json`. The main target is
  the devUrl page; each design preview iframe is its own target.
- Use node (the app requires >= 22.12) with its global `WebSocket`, no
  package needed (`ws` is not in `app/node_modules`), and
  `Runtime.evaluate`.
- React-controlled inputs: set the value through the native
  `HTMLInputElement.prototype` value setter, then dispatch a bubbling
  `input` event. Plain `.value =` is ignored by React.
- Buttons: find by `innerText` and `.click()`.
- Keys and terminal text: `Input.dispatchKeyEvent` / `Input.insertText`.
- New Room's folder field accepts a typed path.
- `Page.captureScreenshot` works only on the top-level target.

Example:

    const targets = await (await fetch("http://127.0.0.1:9223/json")).json();
    const main = targets.find((t) => t.type === "page" && t.url.includes("1421"));
    const ws = new WebSocket(main.webSocketDebuggerUrl);
    await new Promise((r) => ws.addEventListener("open", r, { once: true }));
    ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: {
      expression: "document.title", returnByValue: true } }));
    ws.addEventListener("message", (m) => {
      console.log(JSON.parse(m.data)); ws.close(); });

## 3. Call the agent API

The URL and token exist only in a harness's environment.

- Add a shell harness in the e2e room; have it write
  `$env:SKEIN_REVIEW_URL` and `$env:SKEIN_REVIEW_TOKEN` to a scratch
  file.
- Call `/api/*` or `/mcp` with `Authorization: Bearer <token>` (see
  `docs/agent-api.md`). MCP is stateless: `initialize` needs no session
  header.
- Never print the token. Delete the scratch file afterwards.
- Design control verbs (`open_design_entry`, `set_design_device`,
  `show_element`, `invoke_element`, `show_changes`,
  `get_design_screenshot`, `show_design_pane`) share a limit of 10
  calls per calling room per minute; refused attempts count too. Reads
  (`list_design_harnesses`, `get_design_state`) are not limited.

## 4. A remote host on the same machine

Run on Windows 2026-12-20 against the #992 design preview tunnel. A
second `skeind` with `--listen` on loopback stands in for a remote host;
it has its own daemon id, so the app does not refuse it as "this
computer's own daemon". Placeholders: `<scratch>` (a scratch dir),
`<repo>` (this worktree), `<port>` (a free port).

Build first, then run the host from a **copy**: a running `skeind.exe`
locks the file, and the e2e app's sidecar build (`build-sidecars.mjs`,
same crates) then fails with "Access is denied (os error 5)".

    cargo build -p skeind -p skein-tray
    copy target\debug\skeind.exe <scratch>\bin\skeind-host.exe

Start it with a different identifier and data dir from the e2e app's
(the identifier names the socket, the data dir holds `skeind.lock`).
`--resource-dir` is the folder that contains `harness-config/`. Capture
the PID (`Start-Process -PassThru`):

    skeind-host.exe --identifier com.timeloop-vault.skein.e2ehost
      --data-dir <scratch>\host-data --resource-dir <repo>\app\src-tauri
      --log-dir <scratch>\host-logs --workspace-root <scratch>\ws
      --listen 127.0.0.1:<port>

Pair. The pairing string is valid 5 minutes, single use, and printed
alone on stdout; never log it:

    skeind-host.exe pair --name <device>
      --identifier com.timeloop-vault.skein.e2ehost --data-dir <scratch>\host-data

In the app, over CDP (section 2): `invoke("hosts_pair", { address:
"127.0.0.1", port, pairingString, deviceName })`. The host then reads
`connected` in `hosts_list`. Pairing writes one Credential Manager entry
under the e2e identifier, account = the host's daemon id.

The New room dialog's host picker (#990) can create the room by hand. A
script sends the command to that daemon instead: `invoke("rooms_execute", { clientId,
daemon: <remote daemon id>, commands: [{ type: "createRoom", room }] })`.
The record that worked: `id`, `name`, `task`, `status`, `badge`,
`activeHarnessId`, `cwd` (a folder under `<scratch>\ws`) and
`harnesses: [{ id, kind: "design", name, status, model, tokens, cwd,
designEntry: "index.html" }]`. This follows the wire types
(`crates/skein-proto/src/rooms.rs`, `room_commands.rs`) and may drift.
The room arrives through `rooms-changed`; click its tab's name over CDP
to make it active and mount the design pane.

What to check:

- The design pane iframe's `src` is `http://127.0.0.1:<port>/preview/<token>/...`
  on a port owned by the app process, not the host's preview port.
- The iframe is its own target in `http://127.0.0.1:9223/json`; read its
  `document.title` and DOM there (the parent cannot: sandboxed,
  cross-origin).
- With plain HTTP to that base: a file over 1 MiB matches its checksum;
  `curl --path-as-is` with `..` spellings gives 404; a wrong `Host`
  header gives 403; an altered token gives 404.

Teardown: `hosts_remove` with `{ daemonId }` for the host you paired
(check with `cmdkey /list` that the credential is gone), then stop the
app's daemon (`daemon_stop` takes `{ reason: "..." }`) and the app as in
section 6, then the second skeind by the PID captured at start. Remove
only the host you paired: other entries in the e2e profile may belong to
another run.

## 5. Gotchas

- The dev exe is `skein-app.exe`, the same name as the release. Stop
  processes and pick windows only by a captured PID, or by a parent
  chain under this worktree's `target\debug`; never by name or title.
- Capture the app's PID when you launch it. Read skeind's PID from
  `<e2e data_dir>\skeind.pid`. The tray has no PID file and needs no
  stopping: it exits when skeind does. Never stop `skeind-dev.exe` or
  `skein-tray-dev.exe` by name; other worktrees and the daily driver
  run the same names.
- TaskStop on a background command can orphan cargo or test children,
  so check by PID that they are gone.
- A stale localStorage `skein:harnessColWidth` from a bigger monitor can
  push the right pane off-screen. Clear it via CDP.

## 6. Cleanup

Do not kill skeind first while the app runs: the app sees the socket
close as a crash and starts a new skeind and tray within seconds
(connect-or-start, `daemon_conn/reconnect.rs`), rewriting `skeind.pid`.
Either:

- (a) Settings -> Daemon -> Stop (or the `daemon_stop` command). That
  marks the app `Stopped` (`daemon_conn/stopping.rs`, `lifecycle.rs`), so
  it does not restart one. Then stop the app by its captured PID,
  including the `msedgewebview2` children of the e2e profile.
- (b) Stop the app by its captured PID (and the webview children)
  first, then re-read `<e2e data_dir>\skeind.pid` and stop that PID.

Quitting the app alone leaves skeind running unless the
`stopDaemonOnQuit` pref is on. The tray exits by itself when skeind's
socket closes (its log says "session ended: the daemon socket closed").
Never stop any of them by name.

The e2e data and log dirs (`%APPDATA%\com.timeloop-vault.skein.e2e`,
`%LOCALAPPDATA%\com.timeloop-vault.skein.e2e`) and the registry key
`HKCU\Software\Classes\skein-e2e` are e2e-only and can stay between
runs. For a clean slate delete them, only after skeind is gone (it
holds locks in the data dir).

## 7. Open gap

macOS is not covered: WKWebView has the Web Inspector rather than CDP.
