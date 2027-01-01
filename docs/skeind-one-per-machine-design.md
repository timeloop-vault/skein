# One skeind per machine (#1204)

Status: steps 1 to 3 are built: accepting connections as a setting (#1208), the
Windows gates (#1209) and the "This computer" page (#1210). The rest is design,
not built. Issue #1204,
covered by epic #1207. Dated
2026-12-31. Decisions are labelled O1 to O16; each says who made it.

A computer runs one skeind. The app, tray, command line and other computers all
reach it, and accepting connections is a setting on it.

**Every "today" fact comes from reading the code at main `014668d`. Nothing was
run on a real machine: no listener opened, nothing paired, nothing checked on
Windows or macOS.** What #1209 later did and tested on Windows is marked as
such. The "as built" sections say how the built steps work now.

D-numbers are decisions in [skeind-p3-design.md](skeind-p3-design.md) unless
another doc is named ([skeind-p3b-design.md](skeind-p3b-design.md),
[skeind-p4-design.md](skeind-p4-design.md)), P-numbers in
[personal-instructions-design.md](personal-instructions-design.md), M-numbers
in [mobile-client-design.md](mobile-client-design.md).

## The principle

Stefan, 2026-12-31, settled:

- Exactly one skeind per machine. The app connects to it, local or remote,
  and never starts its own beside a running one.
- Headless or app-started, it is the same skeind. Today's split is a bug.
- skeind is "just a daemon that can be connected from another daemon with
  pairing".
- Stefan does not stand by D8 (Windows left out as a host).

## The picture

```mermaid
flowchart TB
  subgraph today ["Today: one computer with both installs"]
    a1["App"] --> d1["App's skeind, app data folder, no listener"]
    r1["Other computers"] --> d2["Host skeind, own folder, listener"]
  end
  subgraph designed ["Designed: one computer"]
    a2["App"] --> one["One skeind, one data folder"]
    t2["Tray"] --> one
    c2["CLI"] --> one
    s2["Auto-start entry"] --> one
    r2["Other computers"] -->|"only if accept connections is on"| one
  end
```

Caption: today two daemons with separate rooms; designed, one daemon with a
switch. Renders "Today", O2, O8 and O10; non-normative.

```mermaid
flowchart TB
  w["1. A local starter wants skeind"] --> c{"2. Connect to the endpoint"}
  c -->|"answered"| u["3. Use it"]
  c -->|"not answered"| s["4. Start skeind"]
  s --> l["5. skeind.lock decides"]
  l --> c2["6. Connect"]
```

Caption: find or start (O4); non-normative.

1. The app, auto-start entry or user in a shell wants a skeind.
2. It connects to the endpoint of (identifier, data folder).
3. An answer is the skeind, used as it is.
4. No answer: it starts skeind.
5. In a race, `skeind.lock` lets one daemon run.
6. It connects to that daemon.

## Today

From code reading only.

- **Host install.** The identifier is `com.timeloop-vault.skein.host`, the
  program is in `~/.local/share/skeind/` and the data is in
  `~/.local/state/skeind/`. The units pass `--identifier --data-dir
  --resource-dir --log-dir --workspace-root --listen`
  (`packaging/skeind-host/skeind.service:27-38`,
  `com.timeloop-vault.skeind.plist:30-65` beside it). There are archives for
  linux-x86_64 and macos-aarch64 only (`docs/skeind-host.md:10-14`).
- **App.** The app starts skeind from beside the app exe (`bundle.externalBin`,
  `app/src-tauri/tauri.conf.json:56`;
  `app/src-tauri/src/daemon_proc.rs:25-139`) with `--identifier --data-dir
  --resource-dir --log-dir [--link-scheme]`, no `--listen` (`:200-215`). The
  identifier is the bundle identifier, and the data dir is Tauri's
  `app_data_dir` (`:173-186`).
- So a computer with both runs two daemons with separate rooms.
- skeind requires `--identifier --data-dir --resource-dir --log-dir`, no
  defaults (`crates/skeind/src/args.rs:49-68,190-193`).
- **Endpoint.** Unix: `<data_dir>/run/skeind.sock`, 0600 in a 0700 dir
  (`crates/skein-daemon/src/transport/listener_unix.rs:24-55`). Windows:
  `\\.\pipe\<identifier>.skeind.<fnv1a64(data_dir)>`
  (`crates/skein-proto/src/wire/endpoint.rs:39-64`). It holds no user name or
  SID. It is per user only because the data dir is under the user's home.
- The app connects first and starts skeind only if nothing answers
  (`app/src-tauri/src/daemon_conn/supervisor.rs:306-413`,
  `daemon_conn/CLAUDE.md`).
- **The guard against two daemons is per data dir.** It is an exclusive
  `skeind.lock` (`crates/skein-daemon/src/instance_lock.rs:91-114`), a 20 s
  wait for a stopping daemon (`crates/skeind/src/lock_wait.rs:22-76`) and the
  Windows pipe first-instance flag
  (`crates/skein-daemon/src/transport/listener_win.rs:22`). Another data dir is
  not detected.
- On a desktop only the app starts skeind. There is no autostart, and the tray
  does not start it. No idle exit was found.
- `--listen` is read once at start (`crates/skeind/src/run.rs:82-108`,
  `crates/skeind/src/net.rs:75-92`); nothing else switches it. There is no
  default bind. An unspecified address is allowed and gets a warning
  (`net.rs:48-54`). Without `--listen` pairing answers `not_listening`
  (`crates/skein-daemon/src/dispatch/devices.rs:30-32`).
- The TCP listener, TLS identity, pairing, device store and peer link have no
  `cfg(windows|unix)` gate in production code (grep, 2026-12-31). The Windows
  installer ships that skeind.
- **Identity.** A daemon's identity is `<data_dir>/daemon-id` (UUID v4,
  `crates/skein-daemon/src/daemon_id.rs:54-74`),
  `<data_dir>/tls/skeind-key.pem|skeind-cert.pem`
  (`crates/skein-daemon/src/tls_identity/mod.rs:41-45`) and the dial secrets in
  `<data_dir>/peers/<daemonId>.json`. Paired devices and link credentials are
  `skein.db` rows with token hashes only
  (`crates/skein-daemon/src/devices/mod.rs:163,259-276`,
  `devices/peer_credentials.rs:70`).
- `pair|devices|peers|update` find the daemon by `--identifier/--data-dir` or
  `SKEIND_IDENTIFIER/SKEIND_DATA_DIR` (`crates/skeind/src/cli/parse.rs:121`;
  D16). Presence is proven only by reaching the owner-only local socket.
- **Client side.** Device tokens are in the OS keychain, where the service is
  the app identifier and the account is the daemon id
  (`app/src-tauri/src/hosts/keychain.rs:53-54`). The host list is `hosts.json`
  in the app data dir (`app/src-tauri/src/hosts/app.rs:201`).
- **Profiles.** The release uses `com.timeloop-vault.skein` (scheme `skein`),
  and the others add `.local`, `.dev` or `.e2e`. Only identifier and data dir
  separate them.
- The agent API binds `127.0.0.1:0`
  (`crates/skein-daemon/src/daemon.rs:514`), so profiles and users cannot
  collide on a fixed port.
- **Versions.** On a build or protocol mismatch the app refuses the link, shows
  a banner, and restarts only on the user's click after listing harnesses
  (`app/src-tauri/src/daemon_conn/supervisor.rs:464-470`, `restart.rs:63-121`,
  `app/src/daemonReplace.ts:118-130`). Auto-update stops the daemon after a
  confirm, installs, and the relaunched app starts the new binary
  (`daemonReplace.ts:63-95`). `skeind update` supports linux-x86_64 and
  macos-aarch64 only (`crates/skeind/src/update/package.rs:7-18`).
- **Quit.** The daemon keeps running unless `stopDaemonOnQuit` is on (default
  off; `app/src/exitGuard.ts:43-48`, `SettingsDaemon.tsx:16`). The tray offers
  Open Skein, a count line and Stop daemon
  (`crates/skein-tray/src/menu.rs:21-102`). `daemon.stop` is `local_only`.
- **Links.** The local daemon dials
  (`crates/skein-daemon/src/peer_link/dial.rs`) with a per-peer link token. The
  daemon code has no "host" kind; the app has `DaemonKind::Local` and
  `Remote`. D6 and "A dials B. B never dials" are
  rules in `docs/skeind-p3b-design.md:247-271,534-535`.
- The Linux release ships AppImage and `.deb`
  (`.github/workflows/release.yml:159-160`). An AppImage has no fixed path for
  its bundled skeind.
- **Known Windows gaps** (from an earlier code reading for #1204). Each says
  what #1209 did about it:
  - The owner-only key check (`crates/skein-pipe/src/win.rs`) compares SDDL
    text and refuses alias accounts (SYSTEM, LocalService, NetworkService,
    probably the built-in Administrator). It never checks the data dir.
    **#1209:** aliases confirmed on Windows, the built-in Administrator
    included; fixed, accounts are compared by SID
    (`crates/skein-pipe/src/acl.rs`). The data dir check, `dir_is_private`,
    is made before skeind listens ("Step 2 as built").
  - The D12 path rule refuses paths over 260 characters and names like
    `aux.rs` (verbatim prefix mismatch), contacts a client-named UNC path
    before refusing it, and one verbatim-prefix tail may pass the gate.
    **#1209:** all three confirmed on Windows and fixed
    ([skeind-p3-design.md](skeind-p3-design.md), "Files and path scope",
    "On Windows"). Drive-letter case was not a gap.
  - The pairing command is quoted for POSIX sh
    (`app/src/hosts/pairCommand.ts`). **#1209:** confirmed broken in cmd and
    PowerShell; fixed, the form asks which system the other computer runs.
  - The hello has no OS field. **#1209:** fixed, the hello reply has `os`.
  - The folder browser containment check is case-sensitive. **#1209:** fixed,
    the app and the daemon ignore case for a Windows daemon.
  - There is no Windows headless package, update target or service.
    **Remains.**
  - D8's environment reason fails for a Windows desktop daemon: `PATH` comes
    from the registry per spawn, and there is no login-shell capture.
- **Also open on Windows:** of #1132, the folder-trust code
  (`crates/skein-daemon/src/structured/trust.rs`) and the libgit2 trace are
  untouched. A folder mounted as a volume inside the scope is refused for
  remote paths.

## Decisions

"Design default" means the design chose it and it is open to change at
review.

### O1. Scope: one per OS user account and build profile

Decided by Stefan.

**Decision.** One skeind per OS user account and build profile. On a
single-user computer with the release build that is exactly one. Dev, local
release and e2e keep their own skeind and data.

**Why.** The data folder already sits in each account's home, so this works
today and there is nothing to build. Profiles stay apart so Skein can be
developed on a computer also used for work.

**Rejected.**
- One across profiles: a dev app with another protocol could not connect, and
  testing a daemon change would stop the daily harnesses.
- One for all user accounts: needs a machine-wide lock and shuts others out.

A machine-wide scope is deferred.

### O2. One home

Design default.

**Decision.** For a profile, identifier = the bundle identifier (release:
`com.timeloop-vault.skein`) and data dir = the standard per-user application
data folder for that identifier, the one the app uses today:

- Windows: `%APPDATA%\<identifier>\`
- macOS: `~/Library/Application Support/<identifier>/`
- Linux: `$XDG_DATA_HOME/<identifier>/`, by default
  `~/.local/share/<identifier>/`

skeind computes both when run with no flags, so app, tray, CLI and auto-start
entry arrive at the same endpoint. The `.host` identifier and
`~/.local/state/skeind` retire. A headless install uses the same identifier and
folder, so an app installed later attaches to the running skeind. Flags stay as
overrides for tests and e2e.

**Resources and logs.** skeind also finds both folders itself. For an app
install the resources are the app bundle's, which are not always beside the
binary (macOS `Contents/Resources`, the Linux `.deb` layout). For a headless
package they are in the folder beside the binary. Logs go to the standard
per-user log folder for the identifier. Today both are required flags
(`app/src-tauri/src/daemon_proc.rs:181` passes Tauri's resource dir).

**Rejected.** A pointer file: it can get out of step, and the lock protects one
folder only.

**Assumption**, to verify when built: skeind computes the folder Tauri's
`app_data_dir` returns on all three systems. Finding resource and log folders
per install kind, and knowing the profile from the build, are new work to
verify.

### O3. The same skeind whoever starts it

Design default.

**Decision.** skeind reads what it needs from its own settings in the data
dir (accept connections, address, workspace root, auto-start) and from its
build (profile, link scheme, resources of its install (O2)). The start command
carries no behaviour.

**Why.** Today the starter's flags decide, so the app's daemon cannot listen.

### O4. Finding and starting

Design default.

**Decision.** Everyone connects first (O2 endpoint) and starts skeind only when
nothing answers.

- May start it: the app, the auto-start entry, the user in a shell.
- May not: the agent API, a remote client, a linked daemon, the tray helper.
- The auto-start entry also starts the tray in a desktop session (O9); the tray
  itself still never starts skeind.
- If it is not running, the local app starts it and a remote client shows it as
  offline.
- Race: the existing `skeind.lock`, the wait for a stopping daemon and the
  first-instance pipe already settle it.

**Why.** Those guards suffice once every starter uses the one data dir: there
are never two daemons on one `skein.db`.

### O5. Which binary runs

Design default.

**Decision.** Where the app is installed, its bundled skeind; otherwise the
headless package's. The auto-start entry points at that binary.

**Open.** Auto-start for the AppImage, which has no fixed path, is either not
offered, or the headless package provides the binary. This is asked in #1211.

**App installed over a running headless skeind** (on the one home). If it is the
same build, the app uses it as it is. If it is another build, the app shows
today's mismatch confirm
(`supervisor.rs:464-470`). On yes it takes over: it disables the package's unit
(`Restart=always` / `KeepAlive` would bring the old binary back), starts its
bundled skeind and, if auto-start was on, re-creates the entry for the app's
binary.

**Rejected.** A separate skeind install everywhere.

### O6. Updates

Decided by Stefan.

**Decision.**
- Where the app is installed, the app's update prompt updates skeind. The
  confirm dialog names running harnesses and connected remote devices.
- A computer without the app keeps `skeind update`.
- Where both are installed, the app's binary runs, the headless package's unit
  is disabled when the app takes over (O5) or at the merge (O7), and
  `skeind update` there says to update through the app.
- D4 (exact `PROTO_VERSION`) stays.

A mismatch cannot lead to a second daemon (one lock); the app only offers the
restart.

**Known limit.** After a protocol change a desktop reached from afar is
unusable until Skein is opened and updated there (for example over remote
desktop). The gap is tooling. A device token is already a full login as the
user (D1), but `skeind update` supports neither Windows nor an app install.
Closing the gap is step 8 (#1215).

**Rejected.** skeind as a separate self-updating install: two things to keep in
step on every desktop.

### O7. Migration: merge once, automatically

Decided by Stefan.

**Decision.** Three cases:

| Computer has | What happens |
| --- | --- |
| App only (every Windows machine; most desktops) | Nothing moves; the folder is already the home. |
| Headless only | The legacy folder is copied to the home: daemon id, TLS key, devices, link credentials and rooms carry over. The unit's `--listen` address and `--workspace-root` become settings and auto-start is turned on, so a computer reachable after a reboot stays so. Paired computers notice nothing. |
| Both | The legacy host install keeps its identity (daemon id, TLS key and certificate, paired devices, link credentials, dial secrets), because other computers know it by those. Rooms, reviews, sign-offs, mail and settings come from both. The app's own list entry for that host is removed, its rooms now being local. Listen address, workspace root and auto-start as for headless only. Devices and computers paired with the old host now also reach the app's rooms; a one-time notice names them. |

Rules:

- The new skeind does the merge at its first start.
- The merge runs only while it holds the lock of both data folders. A daemon
  that is still running on either folder is stopped first, and its folder is
  never copied live. In the "Both" case an old-build daemon is stopped through
  the app's takeover confirm (O5), which names its running harnesses.
- It works on copies and is all-or-nothing.
- The legacy host folder stays untouched. The app's folder is the home and is
  written to, so a dated copy of it is taken first.
- On any failure the computer stays on the old layout and says why.
- In the "Both" case, and when the app takes over (O5), the old unit is
  disabled, not deleted. In the "Headless only" case the unit keeps working
  through the legacy start.
- Way back: install the previous version, restore that copy and re-enable the
  old unit. The legacy folder is as it was. This also revives devices and links
  revoked since the merge, because the old folders keep keys and device rows.
  So delete the legacy host folder and the dated copy of the app's folder once
  satisfied.
- **Legacy start.** A headless install's unit passes `--identifier
  com.timeloop-vault.skein.host --data-dir ~/.local/state/skeind --listen ...`,
  and `skeind update` never rewrites a unit
  ([skeind-host.md](skeind-host.md), update section). So a start with the
  `.host` identifier is a legacy start: skeind runs the migration, then runs on
  the one home and ignores the legacy flags. The unit keeps working; a flagless
  one replaces it when the auto-start setting is first changed.
- **Legacy CLI.** The host guide sets the legacy `.host` identifier and data
  folder for the CLI commands, by flag or by `SKEIND_IDENTIFIER` and
  `SKEIND_DATA_DIR`. `pair`, `devices`, `peers` and `update` map these to the
  one home in the same way, so they never act on the stale legacy folder.

Two points are **not settled**. They are settled in #1213 before the merge is
built. One is what to do on a room id collision. The other is what on other
computers refers to the desktop daemon's old id (links it dialled, queued
mail).

Consequence: links that the app's skeind had dialled must be set up again.
Unverified whether its dial secrets can carry over.

### O8. Accept connections

Design default, open to change at review. The switch itself (off by default,
only the user turns it on) is a requirement of #1204.

**Decision.** A setting, off by default, stored in the daemon's settings.

- **Who.** Only a local client can change it, through Settings ("This
  computer"), or `skeind accept on|off|status` without the app. Remote devices
  and linked daemons are refused `local_only`. There is no agent API verb.
- **Effect.** It applies at once, without restarting skeind, and harnesses keep
  running. This is new work, because today the listener exists only from
  process start. Off closes remote
  connections after a confirm that names them and keeps pairings. It stops
  incoming connections only; links this computer dials stay up until paused or
  removed.
- **Address.** The user picks one of the computer's addresses; "all" is offered
  with a warning, never chosen silently. The port is 7443 by default (for
  example `100.64.0.5:7443`). If the address is not up yet (a VPN after sign-in),
  skeind retries. An advertised address or name is a separate
  field (mobile M7 needs it). A private overlay (VPN or mesh) address is
  recommended and the old model assumes it ([remote-mode.md](remote-mode.md),
  security model). A LAN address or "all" exposes the port on whatever network
  the computer joins, and the retry binds again when another network hands out
  the same address.
- **Windows.** skeind on Windows does not listen while its data folder is not
  private to the user, whoever asks; hiding the switch would not be enough.
  The path rule and key check gaps under "Today" were fixed first (#1209,
  "Step 2 as built").
- **Workspace root.** It is optional and uses the same flow. Without it remote
  devices cannot create rooms (D18).
- **Windows firewall.** Skein assumes Windows shows no prompt, so that a block
  is silent. The "This computer" page names what can stop a connection (the
  network's access rules, a firewall on the computer), gives a command to check
  the port from the other computer and, on Windows, a firewall command to copy.
  Skein adds no rule ("Tested and assumed").
- `--listen` stays as a test override; it wins, and the UI shows it as set by
  the start command.

**Rejected.** On by default; restart to apply; switching from a paired device.

### O9. Seeing that it is on

Design default.

**Decision.**
- The tray shows an icon state and "Accepting connections on <address>, N
  devices".
- Settings "This computer" shows the state, the address, and each device (name,
  kind, paired when, last seen, connected now) with revoke.
- A status bar segment shows while it is on.
- An OS notification is sent when it is turned on and when a device pairs.
- **With the app closed.** Today only the app starts the tray
  (`supervisor.rs:530`) and sends OS notifications. Designed: an automatic start
  in a desktop session also starts the tray, which sends the two notifications
  when the app is not running. With no desktop session the state shows only in
  `skeind accept status` and `skeind devices`.

**Why.** The switch widens who can reach the computer: its state must show
without opening Settings.

### O10. Auto-start

Decided by Stefan.

**Decision.** A separate setting, "Start skeind automatically", in app and
tray. Accepting connections does not need it: an app-installed skeind that
accepts connections stays up until stopped. It is off by default for an app
install and on for a skeind-only install; the app can change either.

**Why.** These are separate wishes: an app user may want one without the other.

The first version starts skeind at sign-in (Windows per-user entry, macOS
LaunchAgent, Linux systemd user unit; lingering gives start at boot, as today).

**After the steps.** A true Windows service (before sign-in) is #1219. It needs
a stored password or SYSTEM, and harnesses would run outside the desktop
session.

**In daily use.** After a reboot the computer is unreachable until Skein is
opened there (off) or someone signs in (on).

### O11. Lifecycle

Design default.

**Decision.**
- Quit leaves skeind running, as today.
- The "stop the daemon when I quit" preference stays; a stop that would cut off
  a connected device or running harness asks first and names them.
- Stop is local only.
- Stop sticks. The auto-start entry starts skeind at sign-in and restarts it
  only after a crash, not after a stop the user asked for. Today's host units
  use `Restart=always` / `KeepAlive`, which would undo a stop at once; the new
  entry must not. A stopped skeind comes back at the next sign-in or when the
  app is opened.
- On sleep, connections drop. The other side shows offline and reconnects.
- After a reboot skeind is back only with auto-start.
- There is no idle exit.
- A locked screen still serves paired devices.

**Why.** A stop must not silently cut off someone working from afar.

### O12. Trust

Design default, open to change at review. See the threat model.

**Decision.**
- D1 is unchanged: a device token is a full login as the daemon's user. That
  reaches further on an everyday desktop than on a development server; the UI
  says so when turning on.
- D11 generalised: pairing opens only from a local client (app button or
  `skeind pair`).
- Any paired device still lists and revokes devices.
- D12 stays hygiene, not a boundary.
- The Windows gaps listed under "Today" are fixed before skeind listens on
  Windows (O8). #1209 did this for the security gaps.

### O13. Links

Design default.

**Decision.** D6 of `skeind-p3b-design.md` ("No host-to-host links") and "B
never dials" are rules about kinds of daemon. Replaced by: a daemon may dial
any daemon that accepts connections and gave it a link credential, and may be
dialled. Each link keeps one dialler and its own token. No relaying: a room on
B cannot reach C through A. This is #1220, after the build steps.

**Why.** The daemon code has no "host" kind; the rules only described which
install could listen.

### O14. Words: "Computers"

Decided by Stefan.

**Decision.** Settings shows "This computer" and "Other computers". "Host"
leaves UI and guides; "headless" only means an install without the app. Code
names can stay. The wording pass is #1217.

**Why.** "Host" names a kind of machine that no longer exists.

### O15. Mobile and push

Design default.

**Decision.**
- #1189 (QR pairing) needs: accept connections on, the advertised address,
  pairing opened from the app with a QR, and the wait, match and confirm step
  on the computer, which is #1216
  (`mobile-client-design.md`, "M7. A QR code from `skeind pair --mobile`,
  confirmed on the host": it had no issue).
- #587 (push) needs nothing new: the push secret file in the data dir
  (skeind-p4-design.md D4) and locally-only notifier settings
  (skeind-p4-design.md D11) fit. "Always-on host" becomes "the skeind that
  holds the harness". A sleeping desktop sends no push.

### O16. Personal rules

Design default.

**Decision.** `docs/personal-instructions-design.md` (on main) must change;
this design does not edit it. #1218 makes the change. The places:

| Lines | What |
| --- | --- |
| 57-66 | P1 cost: "two desktops never sync directly (P18)" |
| 124-138 | P5: a desktop's daemon is reached by that app only |
| 176-180 | P8 cost: local edits go out to hosts, host edits wait |
| 248-256 | P13: export reaches a machine "not linked" |
| 258-269 | P14: consent is asked per remote host; local is implicit |
| 290-306 | P16: out to hosts automatic, back only on a yes |
| 308-323 | P17: hosts are only the user's; one store per daemon |
| 325-332 | P18: a host is "a separate skeind service", a desktop daemon has no listener |
| 334-340 | P18 example: desktops meet only via a Linux host |
| 345-346 | "nothing connects two desktop apps' daemons today" |
| 354-357 | Desktop B paired as a host gets a separate store; with one skeind it is B's own |
| 601-669 | Sync: the local daemon is the reference, hosts are copies |
| 671-673 | Consent question compares a host with the app's daemon |
| 675 | Two desktops sync through a shared host |
| 677-681 | Windows host unsupported; "separate from the Windows app's own daemon" |
| 683-693 | Sync only via a visiting app; consent is app-side |
| 695-712 | Switching "a host" off stops or deletes its copy |
| 750-751, 774-775 | Direct desktop-to-desktop sync left out |
| 760-771 | Issues: local-only editor, per-host consent and card |
| 788-791 | Proposals: devices write to "a host", its copy loses |

One-way automatic with reviewed incoming can remain as a policy, but the split
no longer justifies it.

## Step 1 as built (#1208)

What differs from or adds to O8 and O9. User view:
[explainers/accept-connections.html](explainers/accept-connections.html).

- The setting is `<data_dir>/accept.json`, written by temp file and rename. A
  missing file is the defaults (off); an unreadable one is off with an error.
- A listener that cannot be set up under the setting is retried every 5 s and
  never stops the daemon from starting.
- Wire: `accept` requests `status` and `set`, protocol 19. `set` refuses with
  `address_required`, `invalid_address`, `invalid_port`,
  `invalid_workspace_root: <why>`, `set_by_start_command`,
  `data_dir_not_private` (Windows, step 2), `save_failed: <why>` or
  `superseded`; remote and linked origins get `local_only`. Off closes the listener even when saving
  fails. A `set` still waiting when a later one has begun to commit is refused
  `superseded`, so an older change cannot undo a newer one.
- Events: `skein://accept-changed` has an empty payload on purpose, because
  remote devices receive events and the status is local only; a local client
  reads it again. `skein://device-paired` carries the device's id and name.
- While `--listen` is given, changes to on/off, address and port are refused
  `set_by_start_command` (`--workspace-root` likewise for the root). A
  `--listen` address that cannot be bound still fails the start.
- The tray shows a line only while accepting or waiting, and counts the
  paired devices connected now. It has no new icon state.
- `skeind accept off` does not ask for a confirmation; it prints the names of
  the devices that were connected.
- The Settings page and status bar came with step 3, listening on Windows with
  step 2.

## Step 2 as built (#1209)

What differs from or adds to O8 and O12.

- Confirmed on Windows and fixed: the owner-only check refused accounts
  written as aliases; the D12 path rule refused long and device-like names,
  contacted a client-named share before refusing it and let a verbatim tail
  leave the root; the pairing command broke in cmd and PowerShell. The hello
  had no OS field, and the folder browser compared case.
- Code: accounts by SID and the folder check in
  `crates/skein-pipe/src/acl.rs`; the string and link screens in
  `crates/skein-daemon/src/win_path.rs` and `win_path/links.rs`, used by
  `dispatch/remote_scope/`; when skeind may listen in `accept/platform.rs`;
  the pairing command in `app/src/hosts/pairCommand.ts`; the hello's `os`.
- Data folder rule, Windows only: the folder's owner and every allow entry
  must be the current user, SYSTEM or Administrators. Otherwise, or when the
  access list cannot be read, the refusal is `data_dir_not_private`. Other
  systems have no check.
- Under the setting, the check runs when it is turned on and before every bind
  attempt. A refused listener is not retried. After fixing the folder, turning
  it on again works without a restart.
- `--listen` is checked once, at start. On a refused folder skeind logs a
  warning, serves the local socket only and reports `data_dir_not_private`.
  Fixing the folder then needs a restart.
- Limits. Rights loosened while skeind is listening do not close the listener.
  With `--listen` the port is bound briefly before the refusal and never
  served. There is no Windows package without the app (#1221), no update from
  afar (#1215) and no start before sign-in (#1219).
- Left of #1132: the folder-trust code
  (`crates/skein-daemon/src/structured/trust.rs`) and the libgit2 trace.

## Step 3 as built (#1210)

What differs from or adds to O8 and O9. User views:
[explainers/accept-connections.html](explainers/accept-connections.html) and
[remote-mode.md](remote-mode.md).

- The page is Settings, This computer (`app/src/thisComputer/`): the switch and
  the state, the address, port and workspace root, Pair a device and the paired
  devices. It reads and changes the local daemon only, whichever daemon the
  other Settings pages show.
- Wire, both in protocol 19: the local-only request `accept.localInfo` (this
  computer's addresses and the path of the skeind program) and `appConnected`
  in the status.
- The addresses come from the `if-addrs` crate
  (`crates/skein-daemon/src/accept/interfaces.rs`), because `sysinfo` drops
  Windows adapters without a hardware address, such as VPN tunnels.
- Turning on always asks first. Turning off asks when a device is connected and
  names the devices. A new address or port while on asks when that cuts off a
  device or opens all addresses. Both also ask when Skein cannot read who is
  connected. An address picked while on applies only with "Use this address".
- An address is preselected only when it is a private overlay one. The user
  chooses every other address, "all addresses" included.
- Pair a device makes the pairing string in the app, while skeind is listening,
  with a countdown of its 5 minutes. The other computer names the device, and
  the token has no expiry. `skeind pair` takes `--name` and `--expires`.
- The device list is the one Settings, Hosts uses, and stays while accepting is
  off, so that a device can be revoked.
- A device's `kind` is what it said it was in its last hello over the network.
  It is for display only, and nothing is decided from it.
- `skein://accept-changed` does not cover devices connecting and disconnecting,
  so the app reads the status every 5 s while the state is not off.
- The status bar segment shows while the state is not off. A click opens the
  page.
- The two notifications (accepting turned on, a device paired) are security
  notices, sent whatever the OS notification setting says. The app sends them.
  While no app on this computer is connected the tray sends them (an app
  connected over the network does not count): it finds them by polling the
  status and the device list (`crates/skein-tray/src/notices.rs`). The tray
  stays silent only when the app was connected both before and after the
  change, so a duplicate is possible. Until #1211 the tray runs only if the app
  has started it since sign-in.
- Limits. The tray's notice on macOS goes through `osascript` and shows under
  another app's name. A click on a tray notice opens Skein on Windows only; on
  Linux and macOS it does not.

## Questions from the brief

| Question | Answered by |
| --- | --- |
| Finding it | O4, O5 |
| Identity | O2, O5, O7 |
| Profiles | O1 |
| Users | O1 (machine-wide scope deferred) |
| Migration | O7 (room id collision and old-id references settled in #1213) |
| Versions | O6 (update from afar is step 8, #1215) |
| Lifecycle | O9, O10, O11 (Windows service is #1219) |
| Accept connections | O8, O9 |
| Trust | O12 and the threat model |
| Links | O13 (#1220) |
| Words | O14 |
| Mobile | O15 |
| Personal rules | O16 |

## Threat model

**Assets.** The user's account (files, credentials, sessions), rooms and
worktrees, device tokens, the TLS key.

**What changes.** An everyday desktop listens on a network: the app's own daemon
gains a remote attack surface.

| Actor | Answer |
| --- | --- |
| Network attacker with no token | TLS only, key pinned at pairing (D2), token checked at the upgrade (D10); off by default; no silent all-interfaces bind. Assumes a private overlay address (O8). Residual: the pre-auth surface (TLS, HTTP upgrade, `POST /pair`) is now exposed on desktops. Whoever sees or copies the pairing string or QR while valid can pair, and it is now on a desktop screen and clipboard; guessing the code is not realistic (128 random bits, single use, 5 minutes, rate limited). |
| A stolen or compromised paired device | Full login as the user (D1), with more reach on a desktop. Mitigation: revoke from any device or locally, a visible device list, a notification on pairing. Residual: no per-device limits. "Local only" stops a network request, not a device that opens a shell here: it can run `skeind pair` to mint further devices, which revoking it does not remove. After revoking, check the accept settings and the device list for unknown devices. |
| An agent in a harness | See below. |
| Another user account on the same computer | Separate data dirs; owner-only socket and pipe. On Windows skeind does not start listening while the data dir lets another account in (SYSTEM and Administrators are allowed). Two accounts cannot bind one port: the second gets a clear error (assumed). |
| A linked daemon | The link token is scoped (mail, room listing). It has no request for changing settings or accept, and cannot answer approvals. But its mail can steer an agent here that then runs local commands; once "may open rooms here" exists and is on, it can run code here (`skeind-p3b-design.md` D2). Turning accept off does not cut off a linked computer this daemon dials. |
| The merge (O7) | Already-paired devices and linked computers gain the app's rooms and folders; the notice names them. The old folders keep the TLS key, device hashes and link secrets; going back, or re-enabling the old unit, revives access revoked since. Delete the legacy host folder and the dated copy of the app's folder once satisfied. |
| Someone at the unlocked or locked computer | Local control is full control, as today. A locked screen does not stop remote use. |

**An agent in a harness, a known limit.** It runs as the user. **Skein cannot
make this a hard boundary.** Skein's own surfaces give it no agent API verb and
refuse remote and linked origins. But a process running as the user can run
`skeind accept on` or `skeind pair`, edit the settings file so listening starts
at the next start, add a device row to `skein.db` with no pairing event, read
the TLS key and link secrets, and stop the tray. Skein shows what goes through
Skein (while the tray or app runs, O9), not what such a process changes in its
files. A host started with `--listen` has this limit for pairing today (D11); a
desktop newly gets it, and remote access made this way has no expiry and
outlives the agent and its room. A candidate for later: refuse a local caller
that descends from a harness process (best effort).

**Windows specifics.** #1209 fixes the path rule gaps (a client-named UNC path
is refused before it is looked at, so no credentials go to that server; long
paths; reserved names) and the key check's alias accounts. skeind listens on
Windows only when the data dir is private (O8). The check is made when
listening is asked for, not while it listens.

**Update path.** Signature checks are unchanged (app and `skeind update`). But a
computer that listens and starts automatically is patched only when someone
opens Skein there and updates (or runs `skeind update` on a headless install);
it can stay on an old build.

**Unchanged:** the token model, TLS, the pairing code and the path rule design
stay as they are.

## Issue split

The issues are filed under epic #1207, smallest useful step first.

### Build steps, in order

1. #1208, the accept-connections setting in the daemon: the setting, the
   listener on and off at runtime, a local-only request, `skeind accept` and
   `accept status`, the tray state line (O8, O9). Listening on Windows waits
   for step 2.
2. #1209, the Windows gates: owner-only check including the data dir, D12 path
   rule fixes, pairing command for Windows shells, OS field in the hello, folder
   browser case (O12). It also checks the path rule for drive letters,
   junctions and case, as #1204 asks.
3. #1210, the "This computer" page: switch, address, workspace root, pairing,
   device list, tray and status bar state (O8, O9). It also adds the two OS
   notifications (accept turned on, a device paired), sent by the app, or by
   the tray when the app is closed. After steps 1 to 3 an app-installed skeind
   on Windows, macOS or Linux accepts connections without a command line.
4. #1211, the auto-start setting and sign-in start on three systems (O10). The
   entry restarts skeind only after a crash (O11), and it starts the tray (O9).
5. #1212, skeind finds its own identifier and folders, resource and log folders
   included; the headless package moves to the one home, with the legacy start;
   no CLI flags needed (O2, O3, O4, O7).
6. #1213, the merge of two installs, with the notice and the dated copy (O7).
7. #1214, the update flow: the dialog names remote devices; `skeind update`
   knows an app install; the app takes over a headless install (O5, O6).
8. #1215, update a computer's skeind from afar. After a protocol change a
   computer reached from afar is unusable until someone opens Skein on it and
   updates. This step gives a way to update it without sitting at it. It needs
   a short design first (O6).
9. #1216, pairing wait, match and confirm, and the advertised address, for
   #1189 (O15).
10. #1217, the wording pass "Computers" in UI and guides (O14).

Steps 5 and 6 ship in the same release. The legacy start of step 5 moves a
computer onto the one home, and a computer with both installs then needs the
merge of step 6.

Steps 1 to 3 are in protocol 19, so
the release-notes rule applies ([remote-mode.md](remote-mode.md)).

Step 2 can be built beside step 1.

### Independent of the order

#1218 brings `docs/personal-instructions-design.md`,
`docs/mobile-client-design.md` and `docs/skeind-p4-design.md` in line with this
design (O15, O16). It can be done first.

### After the steps

- #1219, a true Windows service. Without it a rebooted Windows computer is
  unreachable until someone signs in (O10).
- #1220, links between any two daemons. Without it rooms on two always-on
  computers cannot message each other directly (O13). How much already works is
  not tested.
- #1221, a Windows install without the app, with its own updates. Without it a
  Windows computer needs the Skein app installed to run skeind.

A machine-wide scope stays deferred with no issue (O1).

## Tested and assumed

**Tested:** "Today" is from code reading; nothing in it was run on a real
machine.

**Tested on Windows 11 for #1209 (2026-12-31):**

- Windows writes SYSTEM, LocalService, NetworkService, Administrators and the
  built-in Administrator as aliases (`SY`, `LS`, `NS`, `BA`, `LA`), so the
  text comparison refused them.
- Canonicalization keeps the `\\?\` prefix on a path over 260 characters and
  on `aux.rs`, `con.txt` or a folder `aux`; these were refused.
- Looking at a share on a documentation address (`192.0.2.1`) took 21 seconds:
  the network was tried before the refusal.
- In a `\\?\` path `b/../c` is one name; appended to a plain path it reached a
  file outside the root.
- Drive-letter case is not a gap: Rust compares it without regard to case and
  canonicalization restores the case on disk.
- A junction is reported as a link. Following one is refused in an ssh session
  (os error 448), so junction tests need a desktop session.
- The POSIX-quoted pairing command broke in cmd and PowerShell.

**Tested live on Windows 11 for #1209 (2027-01-01, `2c1fea8`, one run):** a
debug build of skeind with its own test identifier and data folder, started in
a desktop session without `--listen`, then `skeind accept on --address <private
overlay address> --port 7443 --workspace-root <folder>`. The client was a small
command-line program on the skein-client crate, on the same Windows machine,
connecting to the private overlay address (not loopback).

- It paired with a string from `skeind pair`. The hello reports the OS as
  Windows, rooms list, and `defaultCwd` answers the workspace root.
- `workspaces.list` and `browse` work, including a folder named `aux` and a path
  of 347 characters (both come back with the `\\?\` prefix).
- Refused: a folder outside the root (`outside_workspace_root`); a share path on
  a documentation address (`outside_remote_scope`, answered at once, so nothing
  was contacted); a pipe path and an fs listing outside the scope
  (`outside_remote_scope`).
- A room under the workspace root was created and listed, its folder listed and
  a file named `aux.rs` read. A room outside the root was refused.
- With Everyone given read access to the data folder, `skeind accept on` is
  refused, the open connection is closed and new connections fail. With that
  access removed it listens again and the device reconnects with its stored
  token.
- A revoked device is refused.

**Not tested in that run:**

- A connection from another computer: it got no answer. Tested for #1210, next.
- A room with a harness, and a clean daemon stop.

**Tested live for #1210 (2027-01-01, builds of its branch before the merge, one
run each):**

- **Another computer reaches skeind on Windows 11**, over the private overlay
  address. A command-line client on a Linux machine paired, created a room
  under the workspace root, read a file and ran a command in a shell harness.
  Revoking cut it off and refused a reconnect. Turning accepting off closed
  the port.
- The earlier timeouts came from the overlay network's own access rules, which
  allowed only the ssh port. With port 7443 allowed there it worked at once.
- Windows Firewall blocked nothing: an inbound rule for the overlay address, for
  any program, already existed on that computer. skeind was started over ssh.
- The app in a desktop session on Windows: the page with the VPN adapter's
  address recommended, pairing, and both notifications from the app and from
  the tray. A click on either in the Action Center opens Skein.
- The app on Linux: the page with pairing over the overlay address on the same
  machine, and both notifications. The tray also announces a new device while
  only an app on the network is connected.
- The app on macOS as the accepting side, used by the app on a Windows computer
  over the private overlay address: pairing from the page, a room created from
  the other computer, work going on there with the app on the Mac closed, and the
  tray's notification. Another skeind on that Mac
  already had port 7443, so 7444 was used. The confirm that names a connected
  device and a revoke were not reported from that run.
- Two apps of different window sizes on one harness made the terminal size flip
  without end. Fixed and tried again there
  ([skeind-terminal-design.md](skeind-terminal-design.md)).

**Assumed, to check when built:**

- That Windows shows no firewall prompt when skeind starts listening. None was
  seen, in one run in a desktop session as a standard user and in later runs
  over ssh, where none could show. Skein assumes none (O8).
- A Windows computer without such an inbound rule: whether its firewall then
  blocks, and the page's firewall command.
- Tauri's data dir equals what skeind computes.
- Resource and log folders found per install kind.
- AppImage auto-start, and the auto-start entry starting the tray.
- The legacy start.
- Whether the app's dial secrets can carry across the merge; room id
  collisions.
- A second account binding a taken port fails cleanly.
- Behaviour on a real Mac with both installs.

## Replaces

| Older rule | Replaced by |
| --- | --- |
| `skeind-p3-design.md` D8: Windows is not a host | Windows can accept connections (O8, O12) |
| `skeind-p3-design.md` D11: pairing only from a host shell | Pairing from a local client (O12) |
| `skeind-p3-design.md` D16: find the daemon by flags or environment | skeind finds its own home (O2) |
| `skeind-p3b-design.md` D6: no host-to-host links | O13 |
| `skeind-p3b-design.md` Direction: "A dials B. B never dials" | O13 |
| `skeind-host.md`: separate identifier and data dir | One home (O2, O7) |

Only accepting connections, the Windows gates and the "This computer" page,
with pairing from the app, are built ("Step 1 as built" to "Step 3 as built").
For the rest the older docs still describe the code.
