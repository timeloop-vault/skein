# Running the checks on Windows over ssh

How to run Skein's full gate (`.githooks/pre-commit`) on a Windows
machine from a worktree on Linux or macOS. First run 2026-12-27, on `8697770`.

On Linux and macOS the Windows-only code (named pipes, ConPTY,
toasts, process trees) is not even compiled. Run this when a change touches
that code, or `cfg(windows)` anywhere.

## Run it

From the worktree, with `<host>` as the machine's ssh name (not written down
here, because this repository is public; recall it from memory or ask the user):

```bash
scripts/windows-check.sh <host>        # the commits on this branch, pushed or not
scripts/windows-check.sh <host> main   # current main on GitHub
```

- Only committed work is checked. The branch goes over as a git bundle, so
  nothing needs to be pushed and no login is stored there.
- Keep the connection open until it ends; an agent runs it as a background
  command.
- All rooms share one clone there, so one run at a time: a second one is
  refused and names the first. If a dropped connection left the lock behind,
  check that nothing is running and that the lock is yours, then remove it:

  ```bash
  ssh <host> 'Get-Process bash,cargo,rustc,node -ErrorAction SilentlyContinue'
  ssh <host> 'Get-Content skein-check\lock\owner'
  ssh <host> 'Remove-Item -Recurse skein-check\lock'
  ```

## Read the result

The last line is the verdict, and the exit code is 0 only when it is good:
`RESULT: healthy, only the known failures` (or `RESULT: the whole hook passed`,
should the known failures ever go away). Until then the hook stops at
"cargo test (workspace)" there, so the script runs the later steps separately.
If the hook stops earlier (fmt or clippy), fix that and run again: the fmt and
clippy steps after it were not checked.

Full output is in `skein-check\<worktree folder>\logs` in the home folder
there, one file per step.

## The 9 known failures

The first 8 failed 5 of 5 times when rerun alone. The script holds the list
(`known`); change it there when a test is renamed or fixed.

| Refused over ssh | Tests |
| --- | --- |
| following a junction | `a_junction_out_of_the_root_is_refused`, `browse_omits_a_symlink_to_outside_and_refuses_to_enter_it`, `diff_ignores_directory_link_and_still_reports_real_changes`, `status_ignores_directory_link` |
| `tasklist`, `taskkill` | `a_stop_request_ends_the_daemon_and_its_harness`, `a_restarted_daemon_runs_its_harnesses_with_no_client`, `sweep_kills_a_matching_orphan_and_spares_a_mismatch`, `on_and_off_while_running_keep_pairings_and_harnesses` |
| performance counters | `smoke_samples_in_range` (skein-sysload) |

A tenth test, `stop_takes_the_childs_descendants_with_it`, fails now and then
(1 of 20 runs alone, 2 of 5 with the other sidecar tests). It kills through
`taskkill` too, so a pass proves little there. The script accepts both outcomes
(`sometimes`).

Windows refuses these to a standard user over ssh outside Skein too: ssh gives
it a network logon in session 0. In a desktop session of the same user on the
same machine all 8 passed (2026-12-27, `8697770`, one run each), so the cause is
the ssh session, not Skein. The tenth test was not part of that run. The ninth
known failure, added with #1209, fails over ssh for the same `tasklist` reason.
It passed in a desktop session, together with the junction tests (2027-01-01,
`2c1fea8`, one run).

So this check does **not** cover those areas. Try a change to junction handling,
process kill or `skein-sysload` in a desktop session on Windows as well. The
skeind test helper `wait_gone` also relies on `tasklist`: with that refused, it
sees every process as gone.

The cross-target clippy step is skipped: only the Windows target is installed.

## The Windows machine

It needs Git for Windows, Node, rustup, the Visual Studio C++ x64 build tools
and an ssh server whose shell is Windows PowerShell (`;` chains commands, `&&`
does not). The first run clones Skein into the home folder, and rustup fetches
the pinned toolchain.

It may be shared: no admin rights, no restart, no changes to what you did not
create, and stop processes only by a PID you captured. Never copy a key, token
or credential there.
