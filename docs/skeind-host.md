# Setting up a skeind host

How to run `skeind` on a headless Linux or macOS machine so the Skein app
can use it as a remote host. The package is issue #993; the design is
[skeind-p3-design.md](skeind-p3-design.md) (D8, D16, "Version skew and
updating a host").

## 1. What the package is

A tar.gz per platform, attached to each GitHub release:

- `skeind-<version>-linux-x86_64.tar.gz`
- `skeind-<version>-macos-aarch64.tar.gz`

There is no Windows package
([#1221](https://github.com/timeloop-vault/skein/issues/1221)). A Windows
computer with the Skein app installed can accept connections; see
[remote-mode.md](remote-mode.md), "A Windows computer as a host". Each archive
has one top-level directory, `skeind-<version>-<label>/`, holding:

- `skeind`, the daemon binary
- `harness-config/`, the bundle skeind injects into harnesses
- `units/skeind.service`, a systemd user unit
- `units/com.timeloop-vault.skeind.plist`, a launchd LaunchAgent

Next to each archive is a `.sig` file. This guide installs everything under
`~/.local/share/skeind/` (program) and `~/.local/state/skeind/` (data, logs).

```mermaid
flowchart LR
    SM["systemd user unit<br/>or launchd agent"] --> D["skeind<br/>~/.local/share/skeind"]
    D --> P["login-shell probe<br/>PATH + environment"]
    P --> H1["claude"]
    P --> H2["opencode"]
    D --- S["state and logs<br/>~/.local/state/skeind"]
    A["Skein app on a laptop"] <-->|"TLS, --listen or accept setting"| D
```

The run-time layout described in sections 3 to 8; the text is authoritative.

## 2. Download and verify

Download with curl, so macOS does not set the quarantine attribute:

```sh
V=0.2.0   # the release version, without the v
OS=linux-x86_64   # or macos-aarch64
BASE=https://github.com/timeloop-vault/skein/releases/download/v$V
curl -fLO $BASE/skeind-$V-$OS.tar.gz
curl -fLO $BASE/skeind-$V-$OS.tar.gz.sig
```

If a browser did the download on macOS, run
`xattr -d com.apple.quarantine <file>` on the archive and, after unpacking,
on `skeind`. The binary is not codesigned or notarized.

The `.sig` is a Tauri updater signature: the base64 of a minisign
signature, made with the same key as the app updater. The public key is
`plugins.updater.pubkey` in `app/src-tauri/tauri.conf.json`, also base64 of
a two-line minisign `.pub` file. To check by hand with
[minisign](https://jedisct1.github.io/minisign/):

```sh
base64 -d < skeind-$V-$OS.tar.gz.sig > skeind.minisig
echo '<pubkey from tauri.conf.json>' | base64 -d > skein.pub
minisign -Vm skeind-$V-$OS.tar.gz -x skeind.minisig -p skein.pub
```

Stock macOS has no `minisign`. Install it with `brew install minisign` on
macOS or `sudo apt install minisign` on Debian and Ubuntu; elsewhere use the
binaries on the minisign page. Or verify on another machine that has it, then
copy the verified archive to the host, for example
`scp skeind-$V-$OS.tar.gz <host>:`.

The signature is also bound to the release version: it is made with
`tauri signer sign --app-version`, which puts the version in the trusted
comment that the signature covers, so a verifier can check the version too.
`skeind update` (section 10) relies on it and does this check for you.

## 3. Install

```sh
mkdir -p ~/.local/share/skeind ~/.local/state/skeind/logs
tar -xzf skeind-$V-$OS.tar.gz --strip-components=1 -C ~/.local/share/skeind
~/.local/share/skeind/skeind --version
```

`--version` prints the release version for a release package (a build from
source prints the Cargo version with a `-dev+<short sha>` suffix).

Put `skeind` on PATH with a link:

```sh
mkdir -p ~/.local/bin
ln -sf ~/.local/share/skeind/skeind ~/.local/bin/skeind
```

Every later `skeind ...` command in this guide, and in
[remote-mode.md](remote-mode.md), relies on this link. `skeind update`
follows the link to the real install, so the link survives updates.
`~/.local/bin` must be on the login PATH (section 4).

The unit files stay in `~/.local/share/skeind/units/`. This is for a first
install; to update a running host, use `skeind update` (section 10).

## 4. Before the service: the login environment

skeind runs `$SHELL -l -i -c` (login and interactive; when the service gives
no `$SHELL`, the shell comes from the account database, #984). It takes PATH
and the whole exported environment from that shell and gives them to every
harness (`crates/skein-daemon/src/pty/probe.rs`,
`spawn_env/login_env.rs`).

So on the host:

- Install Claude Code and opencode, each by its own docs
  (https://code.claude.com/docs for Claude Code).
- Make sure `claude`, `opencode` and `skeind` are on PATH in that shell.
  Claude Code's installer puts `claude` in `~/.local/bin`, which is not on the
  macOS login PATH by default, and the `skeind` link from section 3 lives
  there too. Add the directory:
  - macOS (zsh is the default login shell):
    `echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zprofile`
  - Linux with bash: the same line in `~/.profile`. If `~/.bash_profile`
    exists, a bash login shell reads it and skips `~/.profile`, so add the
    line there instead. zsh on Linux uses `~/.zprofile`.
- Export everything else a harness needs there too.

Check with `$SHELL -l -i -c 'command -v claude opencode skeind'`. Expect one
path per tool. A missing tool prints nothing, with no error. `-l -i` matches
the probe (login and interactive), so it also reads rc files such as
`~/.zshrc` or `~/.bashrc`.

The probe runs once, when skeind starts. After you change the login profile,
restart skeind if it is already running (`systemctl --user restart skeind`
on Linux,
`launchctl kickstart -k gui/$(id -u)/com.timeloop-vault.skeind` on macOS).

The service's own environment is deliberately bare (for example
`PATH=/usr/bin:/bin...`). The login-shell probe supplies PATH and the rest of
the login environment to harnesses. systemd user units and launchd both set
`SHELL` for the process; when it is absent, skeind reads it from the account
database (#984).

## 5. Claude Code login on the host

Skein forwards and provisions no credentials. Claude Code logs in on the host
itself.

- Over SSH run `claude auth login` (or `claude`). Open the printed URL in a
  browser on your own machine and paste the code back. On Linux the login is
  stored in `~/.claude/.credentials.json` (mode 0600), which the harnesses of
  the service user read.
- On macOS the login goes to the login Keychain. In an SSH session that
  Keychain is often locked, and Claude Code then falls back to
  `~/.claude/.credentials.json`. `claude doctor` warns "macOS Keychain is not
  writable"; the documented fix is
  `security unlock-keychain ~/Library/Keychains/login.keychain-db`. Whether a
  LaunchAgent can read a Keychain item is not documented, so on a macOS host
  use the token below.
- Token route, both OSes: `claude setup-token` prints a one-year OAuth token
  (Pro, Max, Team and Enterprise plans) and saves nothing. Export it in the
  login profile from step 4, not in the unit file, so no secret sits in a
  unit: `export CLAUDE_CODE_OAUTH_TOKEN=...`. The probe carries it to the
  harnesses, but only at skeind start, so restart a running skeind to pick it
  up: on macOS `launchctl kickstart -k gui/$(id -u)/com.timeloop-vault.skeind`,
  on Linux `systemctl --user restart skeind`. Running harnesses on the host
  stop; conversations resume. On a first install, with the service not
  started yet (sections 7 and 8), there is nothing to do. The same holds for
  any later change to the token, `ANTHROPIC_API_KEY` or `CLAUDE_CONFIG_DIR`.
- `ANTHROPIC_API_KEY` works for API billing. Precedence is
  `ANTHROPIC_API_KEY`, then `CLAUDE_CODE_OAUTH_TOKEN`, then `/login`
  credentials, so a stale API key overrides a subscription.
- If you use `CLAUDE_CONFIG_DIR`, export the same value in the login profile.
- `claude auth status` shows the login state.

Sources: https://code.claude.com/docs/en/authentication and
https://code.claude.com/docs/en/troubleshoot-install.

## 6. The host-command variables (D16)

`skeind pair`, `skeind devices`, `skeind accept` and `skeind update` (here `skeind` is the
`~/.local/bin` link from section 3) find the running
daemon from flags or environment. Put these in the login profile so they work
from an SSH shell:

```sh
export SKEIND_IDENTIFIER=com.timeloop-vault.skein.host
export SKEIND_DATA_DIR=$HOME/.local/state/skeind
```

The units set the same values. A wrong value gives "no daemon found".

> **Replaced by** [skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
> (O2 and O7, #1204), not built yet: skeind uses the app's identifier and data
> folder, not separate ones, and merges the two on computers that have both.
> The text here still describes the code.

`skeind devices` lists the paired devices and `skeind devices revoke <id>`
revokes one. Linked daemons have the same kind of commands, found the same
way:

```sh
skeind peers                              # linked daemons, state, rooms switch
skeind peers rooms <daemon-id> on|off     # the rooms switch for one of them
skeind peers revoke <daemon-id>           # revoke its credential
```

`skeind peers` lists the links this daemon dials, then the credentials it has
accepted. A dialed link that cannot work reads `refused`, with the reason.
Revoked and expired credentials are `refused` too, after the active ones; they
are not links. `peers rooms` sets the switch for both directions;
`peers revoke` acts on accepted credentials only.

The rooms switch has no effect yet. Leave it off. See
[remote-mode.md](remote-mode.md), "Link the two daemons", for why.

Links are made in the app: **Link daemons** in the host's card under Settings,
Hosts (see [remote-mode.md](remote-mode.md), "Link the two daemons"). The host
then lists the linked computer. With no link and no credential, `skeind peers`
prints "no linked peers".

## 7. Start with systemd (Linux)

```sh
mkdir -p ~/.config/systemd/user
sed -e 's|@WORKSPACE_ROOT@|/home/you/code|' \
    -e 's|@LISTEN@|100.64.0.5:7443|' \
    ~/.local/share/skeind/units/skeind.service \
    > ~/.config/systemd/user/skeind.service
systemctl --user daemon-reload
systemctl --user enable --now skeind
loginctl enable-linger "$USER"
```

- `@WORKSPACE_ROOT@` is the folder holding the checkouts. It must exist
  (D18); without it the host is listed but disabled.
- `@LISTEN@` is the address and port other devices connect to. The design's
  network is Tailscale, so use the host's Tailscale address. An unspecified
  address (`0.0.0.0`) listens on every interface and is logged as a warning.
  `--listen` overrides the saved accept setting (see "Accept connections as a
  setting" below).
- The workspace root path must contain no spaces and no `%`: systemd splits
  `ExecStart` on spaces and reads `%` as a specifier.
- The unit also sets `SKEIND_LINK_SCHEME=skein` (see "Room links" below).
- `enable-linger` starts the service at boot without a login session. A host
  whose polkit policy refuses it needs `sudo loginctl enable-linger "$USER"`.
- A `--listen` address that is not up yet at boot (Tailscale, say) fails the
  bind and so the start; the unit's `Restart=always` retries it. The accept
  setting retries by itself instead, with the daemon running.

Check with `systemctl --user status skeind` and
`journalctl --user -u skeind`.

## 8. Start with launchd (macOS)

```sh
mkdir -p ~/.local/state/skeind/logs ~/Library/LaunchAgents
sed -e "s|@HOME@|$HOME|g" \
    -e 's|@WORKSPACE_ROOT@|/Users/you/code|' \
    -e 's|@LISTEN@|100.64.0.5:7443|' \
    ~/.local/share/skeind/units/com.timeloop-vault.skeind.plist \
    > ~/Library/LaunchAgents/com.timeloop-vault.skeind.plist
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.timeloop-vault.skeind.plist
```

The log directory must exist first: launchd does not create it.

- Restart: `launchctl kickstart -k gui/$(id -u)/com.timeloop-vault.skeind`
- Stop: `launchctl bootout gui/$(id -u)/com.timeloop-vault.skeind`

A LaunchAgent runs inside the user's login session, so for a headless start
the Mac must log that user in at boot (automatic login). A LaunchDaemon
variant is not provided.

Known limit: macOS Local Network privacy blocks harnesses that skeind
starts from reaching servers on the local network (LAN addresses). Every
harness is a child of skeind, and as a launchd agent it gets no permission
prompt, so the traffic is denied silently. Point such a service at an
address that is not on the local network, for example the Tailscale address.
Loopback is not affected. See the note in section 9 and
[#1048](https://github.com/timeloop-vault/skein/issues/1048).

### Room links

Both units set `SKEIND_LINK_SCHEME=skein`. It is the scheme of the room and
harness links that agents on the host print. Such a link opens the released
Skein app on the desktop that is paired with the host. Without the variable,
agents get no links. It is a variable and not a flag because an older skeind
ignores an unknown variable but refuses an unknown argument, so a downgrade
still starts.

A unit without this line gets no links until you add it to the installed
unit, because `skeind update` does not touch it.

With systemd, add this line under `[Service]` in
`~/.config/systemd/user/skeind.service`:

```ini
Environment=SKEIND_LINK_SCHEME=skein
```

Then run `systemctl --user daemon-reload && systemctl --user restart skeind`.

With launchd, add these two lines inside the `EnvironmentVariables` dict in
`~/Library/LaunchAgents/com.timeloop-vault.skeind.plist`:

```xml
<key>SKEIND_LINK_SCHEME</key>
<string>skein</string>
```

Then reload the agent with the `bootout` and `bootstrap` commands above.
`kickstart` alone does not reread the plist.

A restart stops the running harnesses; conversations resume. A skeind that
does not know the variable ignores it, so update the installed one too
(section 10).

### Accept connections as a setting

Instead of `--listen`, the address can be a saved setting of the daemon
(#1208). It is off by default, is stored in `accept.json` in the data folder,
applies at once and leaves running harnesses alone.
[explainers/accept-connections.html](explainers/accept-connections.html) shows
how it works. With the variables from section 6 set:

```sh
skeind accept status
skeind accept on --address 100.64.0.5 --workspace-root ~/code   # port 7443
skeind accept on --port 8443                                    # change one thing
skeind accept on --no-workspace-root                            # clear the root
skeind accept off                                               # pairings are kept
```

- `--address` is needed the first time. Use an address on your private
  network.
- If the address is not up yet, or the port is taken, the daemon keeps running
  and tries again every 5 seconds. `status` says why.
- `off` closes the incoming connections without asking and prints the devices
  it disconnected.
- **`--listen` wins.** While the start command has it, `accept on` and
  `accept off` are refused. The same goes for the workspace root and
  `--workspace-root` or `SKEIND_WORKSPACE_ROOT`.

The shipped units keep `--listen` and `--workspace-root`. To use the setting,
edit the installed unit and remove them:

- systemd: delete the `--listen` line (and `--workspace-root`, if the setting
  should hold it) from `ExecStart`, and the `\` at the end of the line that is
  then last. Run `systemctl --user daemon-reload && systemctl --user restart
  skeind`.
- launchd: delete the flag's `<string>` and its value's `<string>` from
  `ProgramArguments`, then `bootout` and `bootstrap` again.

Then run `skeind accept on`. A skeind older than the setting does not read
`accept.json`, so after a downgrade such a host listens only with `--listen`.

## 9. Check that it works

- [ ] `~/.local/state/skeind/logs/skeind.log.*` contains
      `probe: captured user PATH shell=... path=...`, followed by
      `probe: captured login environment shell=... vars=N names=...`. The PATH
      should contain the directory of each tool `command -v` found in
      section 4. Failures start with `probe:` (deadline exceeded, spawn
      failed, unsupported shell).
- [ ] `skeind pair --name <laptop>` prints a `skeinpair1...` string. The
      daemon must be listening, by `--listen` or `skeind accept on`; if not,
      the answer is `not_listening`.
- [ ] In the app on the laptop, add the host with that string.
- [ ] Open a room on the host, start a claude and an opencode harness, and
      see both answer.

Caution: `launchctl print gui/$(id -u)/com.timeloop-vault.skeind`,
`/proc/<pid>/environ` and the log's `captured login environment` line show
environment variable names (`launchctl print` also shows values). These can
include secrets such as API keys. Filter them, or do not paste them.

Troubleshooting: a harness on a macOS host cannot reach a server on the
LAN. For example, an MCP server at a LAN address fails at once with
`ECONNREFUSED` (about 15 ms in the case reported in #1048), while the same
request from an ssh login shell on the Mac works. macOS Local Network
privacy attributes the harness's traffic to skeind, which is ad-hoc signed
with an identifier (`skeind-<hash>`) that changes with each build. A launchd
agent is never asked, and even a grant made by hand would name that build's
identifier and would likely stop applying after `skeind update`.

To confirm, run this on the Mac in a second terminal:

```sh
log stream --info --predicate \
  'process == "UserEventAgent" AND eventMessage CONTAINS "LocalNetwork"'
```

While the log stream runs, run this in a shell harness in a room on the
host, then again from an ssh login shell:

```sh
curl -v http://<lan-host>:<port>/
```

It is refused at once in the harness, with the log line
`LocalNetwork: found bundle id skeind-<hash> by PID` at the same second,
and connects over ssh. Workaround: use an address
that is not on the local network, such as the service host's Tailscale
address (`100.x.y.z`). Loopback is not affected. See
[#1048](https://github.com/timeloop-vault/skein/issues/1048).

## 10. Updating

Run `skeind update` on the host, as the user the daemon runs as. It
downloads the release package, checks its signature, replaces the program
and asks the running daemon to stop, so the service manager starts the new
binary.

```sh
~/.local/share/skeind/skeind update                    # the newest release
~/.local/share/skeind/skeind update --version 0.2.1    # a given release
```

`--version` takes the version with or without a leading `v`. Without it the
command reads the `version` in the newest release's `latest.json`, the same
manifest the app updater uses (it skips prereleases).

It finds the daemon like `skeind pair` does: `--identifier` and `--data-dir`,
or `SKEIND_IDENTIFIER` and `SKEIND_DATA_DIR` (section 6). The guide's units use
`com.timeloop-vault.skein.host` and `~/.local/state/skeind`. If no daemon is
running for those values, it says "no daemon found for identifier ... and
data dir ..." and does nothing else.

What it does, in order:

1. Connects to the running daemon. A daemon with another protocol version
   than this binary is refused with "the running daemon and this skeind are
   different versions ...", and nothing else happens.
2. Checks the host: Linux x86_64 or macOS arm64, and a build that carries the
   update key. Nothing in the install directory is touched yet.
3. Finds its install directory and checks, without a lock, that it looks like
   a host package install or an interrupted one (`harness-config` and `units`,
   or their `.old` copies, beside the binary). The copy bundled with the
   desktop app refuses with "this skeind was not installed from the host
   package; ...", and creates no file.
4. Takes an exclusive lock on `.update.lock` there. A second `skeind update`
   at the same time stops with "another skeind update is running here". The
   lock file stays on disk.
5. Repairs an interrupted earlier run (see below), then checks that
   `harness-config` and `units` sit beside the binary.
6. Picks the version, with the installed binary (the one running the command)
   as the baseline, not the running daemon. The same version without
   `--version` prints "is up to date" and changes nothing. If the daemon runs
   another build than the installed binary, it says so instead: "skeind X is
   installed but the running daemon is Y; restart the service to finish". A
   newest release older than the installed binary is refused unless
   `--version` names it. An explicit `--version` may reinstall or downgrade.
7. Downloads the `.sig` and the archive from the GitHub release into memory
   (16 KiB and 256 MiB caps, HTTPS only; the `latest.json` manifest is capped
   at 1 MiB). Each request has a 30 s connect timeout and a 600 s overall
   timeout. Redirects are followed up to 10 hops, and a hop to plain http is
   refused unless it goes to loopback.
8. Verifies the signature against the key built into `skeind`. The signed
   comment must name this archive and this version, so an older package
   cannot be served in place of a newer one. Nothing is written to the install
   directory before this passes.
9. Unpacks into `.update-staging/` inside the install directory (at most
   512 MiB unpacked), and refuses any path outside the package, `..`,
   absolute paths and links.
10. Runs the staged binary once as `skeind --version`. Its output must contain
    the target version as a whole token.
11. Replaces `harness-config/` and `units/`, then `skeind` last, each by
    rename. The binary is never missing. A failure puts the directories back.
    If the rollback itself fails, the error ends with "the install may be
    inconsistent; run skeind update again".
12. Sends the daemon `stop`, then waits up to 60 s for a new daemon.

How the run ends after the stop:

- A daemon comes back at the target version: "skeind X is running", exit 0.
- A daemon answers but refuses this binary's hello for its protocol version
  (this running command is the old binary, so this is what an update across a
  protocol bump looks like): "skeind X is installed and a daemon speaking
  another protocol version (protocol N) answers", exit 0. The refusal carries
  the daemon's protocol version, not its build, so the build is not checked.
- A daemon comes back at another version: an error naming both, exit 1.
  Check the service manager's unit.
- The stop request fails: an error saying the new version is installed and
  that restarting the service finishes the update, exit 1. The same holds when
  the daemon cannot be reached for the stop for any reason other than
  "nothing is listening", a protocol mismatch included.
- Nothing listens any more when the stop is sent (the daemon went away
  meanwhile): a line saying to start it, exit 0.
- No daemon comes back within 60 s: it prints "skeind X is installed, but no
  daemon came back within 60 s; if no service manager runs skeind here, start
  it yourself" and exits with status 3. A script can tell this from a failed
  update (status 1). A host started by hand always ends this way and must be
  started again.

Running harnesses on the host stop; conversations resume. The installed unit
(`~/.config/systemd/user/skeind.service` or the plist in
`~/Library/LaunchAgents/`) is not touched, only the templates in `units/`. If
you want a changed template, redo the `sed` from section 7 or 8.

The service manager restarts the daemon (systemd `Restart=always`, launchd
`KeepAlive`).

The host needs HTTPS to github.com, the system CA bundle (`ca-certificates`
on Linux) and write access to the install directory.

An app update that bumps the protocol leaves the host as "needs update" until
it is updated.

### An internal mirror

`SKEIND_UPDATE_URL` replaces the release base URL. Use it to update from an
internal mirror. The URL must be https, or http on loopback only. The
signature check still applies with the built-in key, so a mirror cannot
install anything unsigned or renamed. But the mirror serves `latest.json`,
which is not signed, so it chooses which signed release is offered as the
newest. A downgrade is still refused without `--version`.

### An interrupted update

The two directories are swapped before the binary. If the host loses power
(or the process is killed) between those steps, it is left with the old
`skeind` beside the new `harness-config` and `units`. The old daemon still
starts, but until you rerun the update, a harness it starts reads the newer
bundle. Run `skeind update` again to finish the update. A directory left
missing with its `.old` beside it is renamed back by the repair at the start
of that run (after the lock, before the layout check). There is no automatic
rollback to the old directories.

### Manual fallback (a stranded host)

Use this when `skeind update` cannot work:

- the host has no route to GitHub;
- there is no service manager to restart it;
- the signing key was rotated, so the embedded key no longer matches;
- the installed binary is too old or too broken to update itself;
- the platform is not supported by the command.

Download and verify the archive per section 2, on a machine that can, and
copy it to the host. Then stop the service, unpack and start it. Never unpack
over a running binary.

```sh
# Linux
systemctl --user stop skeind
tar -xzf skeind-$V-$OS.tar.gz --strip-components=1 -C ~/.local/share/skeind
systemctl --user start skeind

# macOS
launchctl bootout gui/$(id -u)/com.timeloop-vault.skeind
tar -xzf skeind-$V-$OS.tar.gz --strip-components=1 -C ~/.local/share/skeind
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.timeloop-vault.skeind.plist
```

Check the result with `~/.local/share/skeind/skeind --version`, which prints
the new version, and see the host shown as connected in the app. Running
harnesses stop; conversations resume.

## 11. Uninstall

Stop and disable the service (`systemctl --user disable --now skeind`, or
`launchctl bootout` as above), remove the unit
(`~/.config/systemd/user/skeind.service` or the plist in
`~/Library/LaunchAgents/`), remove the link `~/.local/bin/skeind`, and remove
`~/.local/share/skeind`.

`~/.local/state/skeind` holds `skein.db`, the device tokens and the TLS key
(`tls/`). Removing it forgets every paired device.
