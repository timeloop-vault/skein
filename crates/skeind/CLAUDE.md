# skeind

The daemon binary (#795): a thin `main` over skein-daemon. `args.rs`, `run.rs` (start order),
`lock_wait.rs`, `seams.rs`, `shutdown.rs`, `signals.rs`,
`logging.rs`, `cli/` (host commands), `update/` (`skeind update`).

## Running and start order

- `--identifier`, `--data-dir`, `--resource-dir`, `--log-dir` (#798) are required with no
  default, so nothing starts a daemon against a real profile by accident. Optional:
  `--workspace-root` (#981), `--link-scheme` (#1093, for room links), `--listen <addr:port>`
  (#978, flag only, no env fallback, the app never passes it; it overrides the
  `skeind accept` setting, and with neither on `skeind pair` is refused `not_listening`).
- Order in `run.rs`: take `<data-dir>/skeind.lock` before anything opens `skein.db` (#798): two
  daemons on one database erase each other's rooms. Then logging, signal handlers, claim the
  socket, bind the listener, build, serve, start the rooms (#800). The socket is claimed before
  `Daemon::build`, which revokes agent tokens and sweeps sidecars.
- A held lock with a serving daemon is refused at once. With nobody serving, the holder is still
  stopping, so it is waited for up to 20 s (#1090). That bound must stay below the app's 30 s
  `start_timeout`.
- The seams are stand-ins for "no in-process client": socket clients get events through the
  `SeqEventSink` subscribers (#796) and answer design, files and capture calls through
  `ClientRouter` (#797).
- Stop (OS signal or stop request) runs `shutdown.rs` and exits 0; non-zero if the room flush
  failed. On Windows a console close leaves only seconds, so rooms are flushed first. A second
  signal is swallowed.
- Logs: `skeind.log.*` in `--log-dir` plus stderr. A dead stderr must stay harmless (#908):
  `eprintln!` panics on a closed pipe, and the app can quit while skeind runs (#895).

## Host commands and update

- `pair`, `devices` (#977), `peers` (#1108), `accept` (#1208) and `update` are clients of the local socket. They
  take no instance lock and build no daemon; they find it by `--identifier`/`--data-dir` or
  `SKEIND_IDENTIFIER`/`SKEIND_DATA_DIR`. The pairing string is a secret: stdout only.
- `skeind update` (#994): nothing downloaded is trusted or run before its signature verifies.
  The public key is embedded by `build.rs` with no run-time override. The `skeind` binary is
  renamed into place last, then the daemon is stopped; exit 3 = installed, but no daemon came
  back. See `docs/skeind-p3-design.md`, "Slice 19 as built (#994)", and `docs/skeind-host.md`.
- `build.rs` derives version and commit by the same rules as `app/src-tauri/build.rs`, so an app
  and skeind from one build match. Keep the two files in step.
