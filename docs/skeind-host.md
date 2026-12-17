# Setting up a skeind host

How to run `skeind` on a headless Linux or macOS machine so the Skein app
can use it as a remote host. The package is issue #993; the design is
[skeind-p3-design.md](skeind-p3-design.md) (D8, D16, "Version skew and
updating a host").

## 1. What the package is

A tar.gz per platform, attached to each GitHub release:

- `skeind-<version>-linux-x86_64.tar.gz`
- `skeind-<version>-macos-aarch64.tar.gz`

Windows hosts are not supported (D8). Each archive has one top-level
directory, `skeind-<version>-<label>/`, holding:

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
    A["Skein app on a laptop"] <-->|"TLS, --listen"| D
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

The signature is also bound to the release version: it is made with
`tauri signer sign --app-version`, which puts the version in the trusted
comment that the signature covers, so a verifier can check the version too.
`skeind update` (#994) will rely on it and do this check for you later.

## 3. Install

```sh
mkdir -p ~/.local/share/skeind ~/.local/state/skeind/logs
tar -xzf skeind-$V-$OS.tar.gz --strip-components=1 -C ~/.local/share/skeind
~/.local/share/skeind/skeind --version
```

`--version` prints the release version for a release package (a local build
prints `0.0.0-dev`).

The unit files stay in `~/.local/share/skeind/units/`. This is for a first
install; to update a running host, stop the service first (section 10).

## 4. Before the service: the login environment

skeind runs `$SHELL -l -i -c` (login and interactive; when the service gives
no `$SHELL`, the shell comes from the account database, #984). It takes PATH
and the whole exported environment from that shell and gives them to every
harness (`crates/skein-daemon/src/pty/probe.rs`,
`spawn_env/login_env.rs`).

So on the host:

- Install Claude Code and opencode, each by its own docs
  (https://code.claude.com/docs for Claude Code).
- Make sure `claude` and `opencode` are on PATH in that shell: export their
  directory (often `~/.local/bin`) from `~/.profile` or `~/.zprofile`, or from
  the rc file your shell reads when it is login and interactive.
- Export everything else a harness needs there too.

Check with `$SHELL -l -i -c 'command -v claude opencode'`. Expect one path
per tool. A missing tool prints nothing, with no error.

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
  harnesses.
- `ANTHROPIC_API_KEY` works for API billing. Precedence is
  `ANTHROPIC_API_KEY`, then `CLAUDE_CODE_OAUTH_TOKEN`, then `/login`
  credentials, so a stale API key overrides a subscription.
- If you use `CLAUDE_CONFIG_DIR`, export the same value in the login profile.
- `claude auth status` shows the login state.

Sources: https://code.claude.com/docs/en/authentication and
https://code.claude.com/docs/en/troubleshoot-install.

## 6. The host-command variables (D16)

`skeind pair`, `skeind devices` (and later `skeind update`) find the running
daemon from flags or environment. Put these in the login profile so they work
from an SSH shell:

```sh
export SKEIND_IDENTIFIER=com.timeloop-vault.skein.host
export SKEIND_DATA_DIR=$HOME/.local/state/skeind
```

The units set the same values. A wrong value gives "no daemon found".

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
- The workspace root path must contain no spaces and no `%`: systemd splits
  `ExecStart` on spaces and reads `%` as a specifier.
- `enable-linger` starts the service at boot without a login session. A host
  whose polkit policy refuses it needs `sudo loginctl enable-linger "$USER"`.
- A `--listen` address that is not up yet at boot (Tailscale, say) fails the
  bind; the unit's `Restart=always` retries it.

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

## 9. Check that it works

- [ ] `~/.local/state/skeind/logs/skeind.log.*` contains
      `probe: captured user PATH shell=... path=...`, followed by
      `probe: captured login environment shell=... vars=N names=...`. The PATH
      should contain the directory of each tool `command -v` found in
      section 4. Failures start with `probe:` (deadline exceeded, spawn
      failed, unsupported shell).
- [ ] `skeind pair --name <laptop>` prints a `skeinpair1...` string. It needs
      `--listen`; without it the answer is `not_listening`.
- [ ] In the app on the laptop, add the host with that string.
- [ ] Open a room on the host, start a claude and an opencode harness, and
      see both answer.

Caution: `launchctl print gui/$(id -u)/com.timeloop-vault.skeind`,
`/proc/<pid>/environ` and the log's `captured login environment` line show
environment variable names (`launchctl print` also shows values). These can
include secrets such as API keys. Filter them, or do not paste them.

## 10. Updating

Until `skeind update` (#994) ships, update by hand: download and verify the
new archive (step 2), stop the service, unpack over
`~/.local/share/skeind` (step 3), and start it again. Never unpack over a
running binary.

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

Running harnesses on the host stop; conversations resume. An app update that
bumps the protocol leaves the host as "needs update" until it is updated.

## 11. Uninstall

Stop and disable the service (`systemctl --user disable --now skeind`, or
`launchctl bootout` as above), remove the unit
(`~/.config/systemd/user/skeind.service` or the plist in
`~/Library/LaunchAgents/`), and remove `~/.local/share/skeind`.

`~/.local/state/skeind` holds `skein.db`, the device tokens and the TLS key
(`tls/`). Removing it forgets every paired device.
