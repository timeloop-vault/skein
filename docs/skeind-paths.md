# Paths: where server-side state lives (#579)

A daemon has no `tauri::App` (#575), so the server-side setup code
cannot ask Tauri where the app data or resource directory is. It reads a
`Paths` value instead. Until #800 the Tauri build filled it from the Tauri
path API (`tauri_paths.rs`, `setup/embed.rs`). Since #800 skeind builds it
from its own `--data-dir` and `--resource-dir` args
(`crates/skeind/src/run.rs`), and the app builds none.

Figure: where each server-side path comes from and who uses it. Renders
`paths.rs` and `daemon.rs` in `crates/skein-daemon/src` and `run.rs` in
`crates/skeind/src`; non-normative, the code is authoritative.

```mermaid
flowchart LR
    A["skeind args: --data-dir, --resource-dir"] --> T["run.rs builds Paths"]
    T --> P["Paths (paths.rs, Tauri-free)"]
    P --> S["spawn settings: settings.json"]
    P --> Q["probe spool files"]
    P --> D["skein.db"]
    P --> O["opencode sidecar records"]
    P --> H["harness config bundle (--plugin-dir, OPENCODE_CONFIG)"]
    C["Still on app.path() in the app: setup/logging.rs (log dir), os_notify.rs (notify icon), updater_proxy/commands.rs. skeind logs to its --log-dir"]
```

`Paths` carries `data_dir` (fatal if unresolvable) and
`resource_dir: Result<PathBuf, String>` (never fatal: the error text
becomes `HarnessConfig::unavailable`). `Daemon::build` (`daemon.rs` in
skein-daemon, #582; it replaced the app's `shared_state.rs` and
`setup/state.rs`) builds the state from a `Paths` and an in-process
transport (skeind's `run.rs` passes `resource_dir: Ok(..)` from its arg) with no Tauri types, so a test can do it in a temp dir. The login-shell probe is a `Probe` parameter,
so tests pass `Probe::Skip`. The log dir is deliberately not in `Paths`:
logging is a client concern.

## Construction order (historical: `setup()`, until #800)

Since #800 the same order is skeind's `run.rs` (`spawn_env`, then
`Daemon::build`, then `start_rooms`); the app's `setup()` no longer does
steps 1 to 8 and only starts its first daemon connect. The list below is
the order the app's `setup()` followed.


1. `Paths` from the Tauri app.
2. Spawn env (creates the data dir, loads settings), then the login-shell
   probe.
3. Updater proxy init (client side, reads `paths.data_dir`).
4. Harness config, from `paths.resource_dir`.
5. Database, then the managers on it and the event sink.
6. Agent API server (`AgentApiState` needs the database; it holds no
   `AppHandle` since #582).
7. Design preview (`PreviewState` needs the database).
8. Manage the database.
9. Window, open request, menu, perf.

Step 2 is `daemon::spawn_env`; steps 4 to 7 are `Daemon::build`, which
returns the two server futures instead of spawning them. Until #800
`setup/embed.rs` called both, managed each piece (the database last) and
spawned the listeners; now skeind's `run.rs` does. The module doc of `setup.rs` now documents the app's own order after #800 (updater proxy, daemon connection, window, open request, menu, perf), not this one.
