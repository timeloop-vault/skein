# Remote mode

How to run harnesses on another machine and drive them from the Skein app
on yours. This is the user guide. The design, with every decision and what
was built, is [skeind-p3-design.md](skeind-p3-design.md); where the two
differ, the design doc's "as built" sections win. Remote mode is epic
#575, phase 3.

## 1. What remote mode is

One app can talk to several daemons at once: the `skeind` it starts on your
own computer, and any number of `skeind` hosts you have paired. A room
belongs to exactly one daemon. Its harnesses, files and review data live
there, and the app shows them next to your local rooms.

What runs on the host, as the daemon's user:

- the harness processes (Claude Code, opencode, shells) in their PTYs;
- the harnesses' transcripts and event streams, and the tailing of them;
- git, the worktree, and the review data (baselines, threads, sign-off);
- the agent API, which listens on the host's own `127.0.0.1` and which
  harnesses on that host reach;
- the design preview server.

What stays on your computer:

- OS notifications, the clipboard, and the opener for URLs;
- the app updater and the `skein` command;
- open-from-outside (`skein .`, `skein://open`), window state, UI prefs;
- the host list and the device tokens (in the OS keychain).

```mermaid
flowchart LR
    subgraph app["Client app"]
        UI["Webview and shell"]
        FWD["Preview forwarder, 127.0.0.1"]
        LD["Local skeind"]
    end
    UI -->|"local socket"| LD
    UI -->|"TLS + WebSocket, private overlay"| SK
    FWD -->|"design.fetch, same connection"| SK
    UI -.->|"same, to host 2 .. N"| HN["Other skeind hosts"]
    subgraph host["Remote host"]
        SK["skeind"]
        PTY["Harness PTYs"]
        TAIL["Transcript and SSE tail"]
        GIT["Git and worktree"]
        API["Agent API, 127.0.0.1"]
        DP["Design preview"]
    end
    SK --> PTY
    SK --> TAIL
    SK --> GIT
    SK --> API
    SK --> DP
```

Figure 1: The app with its local daemon and remote hosts. Renders sections 1
and 2 of this guide and "Design preview tunnel" in
[skeind-p3-design.md](skeind-p3-design.md); the text is authoritative
(non-normative). The preview of a remote room is pulled through the daemon
connection by the app's own loopback forwarder, so the host opens no second
port.

## 2. Requirements and security model

- **Off until you turn it on.** A daemon takes network connections only when
  its accept connections setting is on, or when it was started with
  `--listen`. Only a local client can read or change the setting (the app on
  that computer, in Settings, This computer, or `skeind accept`); paired devices and linked daemons are
  refused `local_only`, and agents get no verb for it. An agent in a harness
  runs as the daemon's user, though, so it can run the command; Skein cannot
  prevent that. Turning the setting off closes the incoming connections and
  keeps pairings, harnesses and the links this computer dials
  ([explainers/accept-connections.html](explainers/accept-connections.html)).
- **A private overlay network.** The design assumes Tailscale or the like.
  Reachability is never the only protection, but do not put the port on the
  open internet.
- **TLS, pinned at pairing (D2).** The host speaks TLS only, with its own
  self-signed certificate. The app pins the SHA-256 hash of the host's
  public key when you pair and accepts nothing else for that host. The name
  and the validity dates are not checked, so a certificate's age never
  forces re-pairing. A different key is never trusted automatically.
- **A device token is a full login (D1).** Whoever holds a paired device's
  token can run commands on the host as the daemon's user. A harness is an
  agent with a shell, so there is no narrower grant. A paired device can also
  list and answer an agent's questions. Revoking the device is the one control
  that matters (section 8).
- **A daemon link is optional.** It has its own token, kept in an owner-only
  file, not in the keychain. It lets the host send mail to your computer and
  list your rooms. See "Link the two daemons".
- **Where the token lives (D3).** The app keeps it in the OS keychain,
  under the daemon's id, and nowhere else. If no keychain or secret service
  is available (or it is locked), pairing is refused before the code is
  spent. There is no file fallback. The host stores only a hash of the
  token, so a copy of its database yields no tokens.
- **Path rule for a remote connection (D12).** Every folder or path a
  remote client names must, after symlinks are resolved, lie under a stored
  room's folder or under the host's workspace root. Creating or repointing a
  room must be under the workspace root. A remote client cannot stop the
  host's daemon (`daemon.stop` is refused `local_only`) and cannot open a
  pairing (D11). This limits accidents; it is not a sandbox, because a
  token is a login.
- **Host systems.** A host runs Linux or macOS, or it is a Windows computer
  with the Skein app installed (section 3). There is no headless Windows
  package ([#1221](https://github.com/timeloop-vault/skein/issues/1221)).
- **A Windows host.** The path rule is hygiene there too. A share path or
  device path named by a paired device is refused before it is contacted,
  except a share that holds a room or the workspace root. skeind does not
  start listening unless its data folder, which holds the TLS key and the
  paired devices, is private to you.

## 3. Set up a host

**A computer with the Skein app installed** needs no command line. Open
Settings, This computer, choose an address and turn on "Let other computers
connect to this one". The address to use is the one on your private network.
Skein asks before it turns on. The port is 7443 unless you change it, and the
workspace root is chosen on the same page. Then pair the other computer
(section 4). The page also shows the paired devices. While the setting is on,
the status bar says so, and a click opens the page. Skein sends an OS
notification when accepting is turned on and when a device pairs, also with OS
notifications switched off in Settings; with the app closed the tray helper
sends them, if it is running.
[explainers/accept-connections.html](explainers/accept-connections.html) shows
the page and the pairing. `skeind accept` does the same from a terminal
([skeind-host.md](skeind-host.md), "Accept connections as a setting").

**A headless host** has no app. The full guide is
[skeind-host.md](skeind-host.md). In outline:

1. Download the signed `skeind-<version>-<os>.tar.gz` from the release and
   unpack it, and link `skeind` into `~/.local/bin`.
2. Install Claude Code and opencode on the host, log in, and make their
   directory part of the login shell's PATH.
3. Start `skeind` under systemd or launchd, and give it an address to accept
   connections on, one of two ways. The shipped units pass `--listen
   <addr:port>` (for example `100.64.0.5:7443`) and `--workspace-root <dir>`.
   Or take `--listen` out of the unit and run
   `skeind accept on --address <ip> [--port <n>] [--workspace-root <dir>]`
   on the host; the setting is saved, needs no restart to change and retries
   an address that is not up yet. See skeind-host.md, "Accept connections as a
   setting".

The workspace root is the folder that holds your checkouts. A "checkout that
already exists on the host" is a main checkout under that root: a directory
whose `.git` is a directory, up to 3 levels down, at most 500 listed.
Worktrees are not listed, and neither are hidden folders or build-output
folders such as `target` and `node_modules`.

Without a workspace root, a client can open the host's existing rooms but
cannot create or repoint one. The host is then listed in the New room host
picker, disabled, with the reason "no workspace root" and how to set one (D18).

### A Windows computer as a host

Install the Skein app, open it, and turn accepting connections on in
Settings, This computer, as above. Without the window, use `skeind.exe`, which
is in the folder Skein is installed in. In PowerShell, in that folder:

```powershell
$env:SKEIND_IDENTIFIER = "com.timeloop-vault.skein"
$env:SKEIND_DATA_DIR = "$env:APPDATA\com.timeloop-vault.skein"   # exactly so, no trailing \
.\skeind.exe accept on --address 100.64.0.5 --workspace-root C:\code   # port 7443
.\skeind.exe accept status
.\skeind.exe pair --name <laptop>                                     # section 4
```

`accept off` turns it off again.

**Windows Firewall may block other computers without showing any message.**
Skein assumes no prompt appears, and adds no rule itself. If another computer
cannot connect, there are several possible causes: the network or VPN between
the two (its access rules must allow the port), or a firewall on this computer.
While skeind listens, the page gives a command that checks the port from the
other computer. It also shows a command for this computer, which a VPN program
may already have made unnecessary. Run it in PowerShell as administrator:

```powershell
New-NetFirewallRule -DisplayName "Skein (skeind)" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 7443 -Program 'C:\path\to\skeind.exe'
```

The page fills in your port and the path of the running skeind.

**The data folder must be private.** Its owner and every account allowed into
it must be you, SYSTEM or Administrators. Otherwise `accept on` is refused
(`data_dir_not_private`; the page says the same in its own words):

> skeind will not accept connections: its data folder can be reached by other
> accounts on this computer; only your account, SYSTEM and Administrators may
> have access. After fixing the folder, run `skeind accept on` again; a skeind
> started with --listen must be restarted.

Remove the other accounts' access to `%APPDATA%\com.timeloop-vault.skein`
(Properties, Security) and turn the setting on again. No restart is needed. A
skeind started with `--listen` must be restarted instead. Rights changed while
skeind is listening do not close the listener.

Limits of a Windows host:

- There is no `skeind update`. Update Skein on that computer, sitting at it or
  over remote desktop
  ([#1215](https://github.com/timeloop-vault/skein/issues/1215)).
- After a reboot it is unreachable until someone signs in and skeind runs,
  which means opening Skein
  ([#1211](https://github.com/timeloop-vault/skein/issues/1211),
  [#1219](https://github.com/timeloop-vault/skein/issues/1219)).

## 4. Pair a device and add the host

Pairing opens only on the host itself, from its app or a shell there (D11),
never over the network.

1. On a host with the app, open Settings, This computer, and choose Pair a
   device. skeind must be listening. The page shows the pairing string, the
   address and port to enter, and how long the code has left.
   On a headless host, run `skeind pair --name <laptop>` instead. Either way
   the string is one line, `skeinpair1.<code>.<key hash>`. The code is 128
   random bits, valid for 5 minutes, and works once. Send it to the other
   computer in private, for example in a chat with yourself or a password
   manager; whoever has it while it is valid can pair. The key hash is the
   host's public key hash from section 2, so the string carries the pin.
   `skeind pair --expires` sets how long the resulting device token lives; by
   default, and from the page, it has no expiry.
2. In the app on your computer, open Settings, Hosts, and choose Add host. Enter
   the device name (required), the host's address (a name or IP, no port, no
   scheme), the port and the pairing string. The form also shows the command
   for a headless host; skip it when the string comes from the page.
3. The app checks the keychain, then redeems the code over the pinned TLS
   connection, stores the token in the keychain and an entry in `hosts.json`
   (daemon id, name, address, port, key hash, device id, enabled, and the
   link's credential ids once linked; no token), and connects. A page with an
   open pairing then says that the device is paired, and lists it.

If the pairing fails after the code was sent, the form clears the string,
because the code is spent. Make a new string. If the app could not
store the device, it can be left on the host with no token here: the
message names its id, and `skeind devices revoke <id>` removes it. An address
that turns out to be this computer's own skeind is refused ("wrong daemon").

A host row in Settings, Hosts has these controls:

- **Connect to this host** off hides the host's rooms and closes its
  connection. The token and the cached room list are kept, and the daemon
  link is paused. On connects again.
- **Remove** removes the daemon link, then deletes the entry, the token and
  the cache. It is refused while this computer's skeind is unreachable. The
  device stays on the host until someone revokes it there.
- **Retry** and **Pair again** appear for the states in section 7. Pair
  again opens the form with the address and port filled in.

With a host enabled, the Settings pages of the Daemon group (Agents,
Context, Environment and Trusted folders) get a host selector at the head of
that group: "This computer" or a connected host. The pages then read and write
that daemon's settings. On Trusted folders a paired client sees and removes
only the folders in its remote scope; the rest are only counted. The branch
template and other UI prefs stay on this computer.

### Link the two daemons

**Link daemons** in a host's card lets the skeind on your computer keep its
own connection to the host's skeind, also when Skein's window is closed. It is
off until you turn it on, and the host must be connected. You need no second
code. Agents on the two machines can then send each other mail and list each
other's rooms.
[explainers/hosts-pairing.html](explainers/hosts-pairing.html) shows how the
link works and what each link state means, and
[explainers/mail-between-daemons.html](explainers/mail-between-daemons.html)
shows how mail travels over it.

**What the other machine can do.** Link only machines you trust.

- An agent there can send text that your agents read and may act on. It can
  wake a waiting agent. Agents are told that mail is content, not a command.
  That lowers the risk but does not remove it.
- The link cannot sign off, answer permission prompts, list or answer an
  agent's questions, or open your files, terminals or settings.

The same holds in the other direction.

What works:

- An agent can write to a room or harness on the other machine, and the one
  that gets the mail can reply.
- Mail that cannot be delivered right away waits and is delivered once, in
  order, later: the other machine cannot be reached or does not answer within
  3 s, the recipient's inbox is full, or older mail for that address is still
  waiting. It waits through a restart and while the link is paused.
- Waiting mail expires 7 days after it was sent. The sending agent gets a
  delivery notice when its mail expires, is refused for good, or is cut off by
  removing the link, as long as its room has a harness that can read mail.
- An agent's message history shows what it sent to the other machine, and
  whether it arrived. A `status:` message sent there shows as the room's last
  status.
- Every agent on the other machine can see all your rooms, archived ones
  included: names, folder paths, branches and the first line of prompts. It
  can see the harnesses of your open rooms and what state they are in. It can
  ask which rooms use a folder. The sign-off is not shared. If your Directory
  tool group is off, your rooms are not listed.
- The other machine keeps the last list of your rooms (names, repo folders,
  branches) with no time limit, until neither side has a link or it learns
  that your Directory tool group is off. While yours cannot be reached, it
  shows that list, marked stale. Removing the link does not delete mail
  already delivered.

What does not work yet:

- Agents cannot open or close rooms on the other machine.

More about the link:

- **Direction.** The app's switch makes your computer connect to the host,
  never the reverse. Mail waiting on the host for your computer is delivered
  when your computer is connected.
- **The secret.** The link has its own token, kept in a file that only your
  user can read, in the local daemon's data folder
  (`peers/<host id>.json`). `hosts.json` holds only its id. Any program that
  runs as your user, agents included, can read the token or change links.
  Whoever has the token can take over the link: receive mail meant for you,
  send mail as your computer, and list the host's rooms. If it may have
  leaked, run `skeind peers revoke <this computer's daemon id>` on the host.
- **Rooms switches.** Once linked there are two, one for each direction, both
  off. They also show if only the host dials your computer. Today they do
  nothing: agents cannot open or close rooms on another machine yet. Your
  choice is stored and is meant to take effect once that ships. A switch then
  gives the other machine full control of the account: it may start agents
  there, and an agent can run any command as that user. A host allowed to open
  rooms on your computer can also reach your other paired hosts. Leave the
  switches off.
- **Off** removes the link and revokes the token on the host. If the host is
  not connected, the revoke is sent when it next connects. Pairing the host
  again also drops the link, so turn it on again.
- **Mail that is waiting.** Turning the link off (or revoking the device that
  made it) ends the mail still waiting on that side, with a notice, if the
  other machine then has no link back. A machine whose token the other one
  revoked keeps its waiting mail until it expires or the two are linked again.
- **Remove while offline.** If you remove a host that cannot be reached, the
  token stays valid there. Run
  `skeind peers revoke <this computer's daemon id>` on the host
  (`skeind peers` lists the ids).
- Revoking a device, or letting it expire, also ends the link tokens it
  created.

## 5. Create a room on a host

The New room form shows a host picker once there is a host besides this
computer. "This computer" comes first, then each enabled host. A host that
is not connected, has no workspace root, is still being checked, or whose
checkout list failed to load is listed but disabled, with the reason in
the option.

- The form's own target decides where everything goes: the folder probes,
  the agent list, the worktree path, the worktree creation and the room
  itself. The local daemon is not involved.
- **Folder.** For a remote host, Browse opens the host folder picker: the
  host's checkouts first, then a browser over the host's folders. It never
  goes above the workspace root. A local target keeps the native dialog.
  The starting folder is the host's remembered last folder if it is under the
  root, else the root.
- **Worktree path.** The proposal is `<repo>-wt/<slug>`, a sibling of the
  checkout, and it must lie under the root. For a checkout at
  `<root>/repo` that holds. If the root itself is the checkout, worktree
  mode is refused and you use the current branch.
- **Remembered choices** (agent, last folder) are kept per host, by daemon
  id. A path from one host is never offered on another.

A folder opened from outside (`skein .`) always makes a room on the local
daemon, even when the active room is remote.

## 6. Working in a remote room

Terminals, the activity feed, Files, review, sign-off, harness phase and
notifications work as they do locally. Whether a sign-off is required is set
on the daemon that owns the room (Settings, Review). Differences, each with its
reason:

- **Host badge.** Top-row room and group tabs of a host show a chip with the
  host's name. Local rooms have none.
- **Strip order.** Local rooms come first, then each host's rooms in
  Settings order, each in its daemon's own order (D13). A drag moves a tab
  inside its own host only. The same repo on two hosts is two groups.
- **File drop is refused.** Dropping a file on a remote terminal inserts
  nothing: the path would name a file on your computer, and there is no
  upload.
- **Terminal path links** are resolved on the host and exist only for paths
  inside a room's folder. Clicking one opens it only in that room's Files
  harness (`.html` and `.htm` in Design); otherwise you get a notice. The
  OS opener is never used, because the file is not on your disk.
- **Design preview** is pulled through the daemon connection by a loopback
  forwarder in the app, one HTTP response per file, in 1 MiB pages. A file
  over 32 MiB is not served (502). While the host is down, a preview
  request fails with 502, and an open preview works again when the link is
  back.
- **Agent design verbs and screenshots do not work on a remote host.** A
  remote daemon is not served the app's webview calls (`design.*`,
  `files.dirty`, capture), so an agent there cannot drive or capture the
  preview (#1021). The preview itself renders here.
- **Agent API.** It is the host's own, on the host's `127.0.0.1`. Agents
  on the host reach it as usual; your computer does not.
- **Daemon control.** The app never starts, stops or restarts a remote
  host's daemon. Use the host's service manager.

## 7. When a host is not available

A host that is not connected keeps its rooms in the strip, dimmed, from a
small cache of the room list (id, name, repo group; no sign-off, no harness
data). The left pane shows a card, and the right pane says "Host not
connected". Skein sends nothing for an offline room. The status bar shows
`<host>: <short word>`, or "N hosts not connected". A disabled host is
hidden, not dimmed.

Settings, Hosts shows the label named in the first column below (a
disabled host reads "Disabled", and one with no state yet "Not connected").
Every refused reason shares the one label "Refused"; the reason is in the
row text. The card title and, in brackets, its status word are in the second
column. "Reconnecting" is a connection that was up and ended without a
refusal, also when the host's daemon announced that it was stopping. The
Settings row's button is "Retry"; the card's is "Retry now".

| Settings label (state) | Card title (status word) | Retried by Skein | What to do |
|---|---|---|---|
| Connecting | Connecting to NAME | not applicable | wait |
| Reconnecting (a live link dropped) | Host offline (offline) | yes, section 10 | wait; there is no button |
| Offline (`failed`) | Host offline (offline) | yes, section 10 | check the host and network, or Retry (card: Retry now) |
| Stopped (the app shut the connection down; you should not normally see it) | Host offline (offline) | no | Retry (card: Retry now) |
| Version mismatch, host older | Host needs update (needs update) | no | run `skeind update` on the host (the card has a Copy button), then Retry (card: Retry now) |
| Version mismatch, host newer | Host is newer than this app (newer than this app) | no | update Skein in Settings, About, then Retry (card: Retry now) |
| Refused, revoked or unauthorized | Access revoked (revoked) | no | Pair again |
| Refused, expired | Access expired (revoked) | no | Pair again |
| Refused, no token | No token for this host (revoked) | no | Pair again |
| Refused, key mismatch | Certificate changed (certificate changed) | no | if the host was reinstalled, remove it and pair again |
| Refused, device limit | Too many connections (refused) | no | close another Skein window or computer using this pairing, then Retry (card: Retry now) |
| Refused, wrong daemon | Different host at this address (refused) | no | remove the host and pair again if you trust it |
| Refused, bad endpoint | Host address not usable (refused) | no | remove the host and pair again |
| Refused, TLS setup | Secure connection not set up (refused) | no | restart or update Skein on this computer, then Retry (card: Retry now) |

Notes:

- "Retry now" asks for one new attempt. It does nothing while Skein is
  already connecting or reconnecting.
- A refused state is never retried, because repeating a refusal only repeats
  the refusal, and repeated 401s lock the address out for a while.
- "Version mismatch" with equal or unreadable numbers shows a plain
  "Version mismatch" card with both values.
- A connected host whose rooms cannot be loaded stays on the Connecting card
  and its cached rooms. The load is retried after 1, 2 and 5 s, then every 5
  s. The reason goes to the log, not the screen.

## 8. Devices

Settings, Hosts has a Devices section in each connected host's row. It is
collapsed and loads when opened. It lists your own device first (marked
"this device"), then active devices by last use, then revoked ones. Each row
shows the name, what kind of client it says it is, paired date, last use,
expiry, revoked date and the number of live connections. The kind comes from
the device's last connection and is for display only. On the host, Settings,
This computer lists the same devices.

- **Revoke** asks first. Revoking another device closes its connections at
  once. Revoking this device disconnects this app, and you must pair again
  with a new pairing string from the host.
- Any paired device can revoke any device (D11), so a stolen device can lock
  the others out until someone runs a host command.
- On the host: `skeind devices` lists, `skeind devices revoke <id>` revokes.
  They find the daemon like `skeind pair` does (`SKEIND_IDENTIFIER` and
  `SKEIND_DATA_DIR`, see skeind-host.md).
- A revoked or expired token is closed on the live connection (reason
  `revoked` or `expired`) and the app shows the matching card. An expired
  token closes within about 5 s of its expiry.
- One device may hold 8 live connections to a host. The ninth is refused
  (the "Too many connections" card).

## 9. Versions and updating

The protocol version must match exactly (D4). It is `PROTO_VERSION` in
`crates/skein-proto/src/lib.rs`. The build string may differ for a remote
host, unlike the local daemon. A mismatch puts the host in "Version
mismatch": its rooms are dimmed, and local rooms and other hosts are
unaffected. The card says whether the host is older (run `skeind update`
there) or newer (update the app).

A host on the same protocol but another build stays connected and usable.
Settings shows the daemon's version as "skeind version": on each connected
host's card under Hosts, and on the Status page for the selected daemon,
local included. A host that is not connected shows no version on its card.
When a host's build differs from the app's, its card adds one of three
notices, with no warning colour:

- Older: run `skeind update` on the host (the card has a Copy button).
- Newer: update Skein in Settings, About, to match it.
- Order unknown (dev, local or prerelease builds): it only says the build
  differs.

`skeind update` installs the newest release.

The app updates itself, so an app update can make every paired host "needs
update" until each is updated. A Windows host is updated through its own app
(section 3). On a Linux or macOS host, run
`skeind update [--version X]` as the daemon's user. It downloads the signed
release package, verifies it, replaces the program, and stops the daemon so
the service manager starts the new one. Running harnesses on the host stop;
conversations resume. After an update across a protocol change the command
reports that a daemon on another protocol answers, and exits 0. Exit
code 3 means it installed but no daemon came back (a host started by hand).
Details and the manual fallback are in [skeind-host.md](skeind-host.md),
section 10.

### Release-notes rule

A release that changes `PROTO_VERSION` strands every paired remote host until
that host runs `skeind update`. The release notes of such a release must say
so near the top, name the old and the new protocol number, and tell users to
update their hosts. A release that does not change `PROTO_VERSION` must not
claim it.

Protocol 19 added the `accept` requests and events (#1208), the host's system
in the hello (#1209), and for the This computer page the request for its
addresses, whether an app is connected and each device's kind (#1210). The
first release
that ships it strands every paired host on protocol 18 or older until
`skeind update` has run there, and its notes must say so.

## 10. Keepalive and reconnect

What the code does today:

- Both sides ping every 20 s. A connection from which nothing arrived for
  60 s is dropped; data, pings and pongs all restart that clock.
- The app retries a lost or unreachable remote host after 1, 2, 5 and 10 s,
  then every 30 s, until it connects, is refused, mismatches, is disabled or
  removed, or you press Retry now. A rate limit's `Retry-After` is a floor:
  the wait is the larger of the two. In the live pass the first attempt
  followed the drop of an established connection at once.
- A close the host announces on purpose (`revoked`, `expired`) is a
  refusal, not a drop, and is not retried. Refused and mismatch states are
  never retried either.
- The local daemon keeps its own shorter backoff (1, 2, 5 s).

These values were checked over a Tailscale link on 2026-12-20 and are
unchanged. The host's 60 s drop, the retry gaps and the 10 s connect timeout
were measured; an idle connection stayed up for 7 minutes, but the 20 s ping
and the client's own 60 s rule were not isolated (the client noticed a lost
link after 31 s, most likely through a failed send). See
[remote-mode-acceptance.md](remote-mode-acceptance.md).

A restart or stop of the host's daemon (a service restart, `skeind update`, a
stop on purpose) is announced to clients. The app treats it like a lost link:
when the connection closes it tries again at once, then by the backoff above,
with no time limit. The announcement does not say whether the daemon comes
back. So a host you stopped on purpose shows Offline, "Retrying by itself",
until you disable it. The local daemon is different: when it announces a stop,
the app does not reconnect.

## 11. Known limits

- File drop into a remote terminal is refused; there is no upload.
- Terminal links in a remote room cover only paths inside the room's folders.
  Unifying local and remote resolution is #1016.
- Agent design verbs and screenshots do not work against a remote host
  (#1021).
- Settings, About does not show the agent API status per selected host
  (#1023).
- A workspace root that is itself the checkout cannot use worktree mode.
- The app cannot stop or restart a remote daemon, or open a pairing on one.
- A failed pairing can leave a device on the host with no token here;
  revoke it there.
- Over a daemon link agents can send mail and list rooms, but not open or close
  rooms (see "Link the two daemons"), and hosts cannot be linked to each other.
- A link that fails while being made can show as refused until you link again
  or turn it off.
- The host rate-limits failed requests per address. Devices behind one
  shared address (a NAT, a subnet router) share a lockout, and a revoked
  device that keeps retrying sees 401 and then 429.
- The cached room list lives in the app's webview storage. It is per app
  profile, and a host removed while the app was closed leaves its entry.

## 12. See also

- [skeind-host.md](skeind-host.md): install, service units, login, update.
- [skeind-p3-design.md](skeind-p3-design.md): decisions D1 to D20 and each
  slice as built, with its known limits.
- [skeind-p3b-design.md](skeind-p3b-design.md): the daemon link.
- [explainers/accept-connections.html](explainers/accept-connections.html):
  turning accepting on, and pairing from the This computer page.
- [explainers/skeind-remote-mode.html](explainers/skeind-remote-mode.html):
  the design as a picture.
- [explainers/hosts-pairing.html](explainers/hosts-pairing.html): pairing
  and connecting as built.
- [explainers/mail-between-daemons.html](explainers/mail-between-daemons.html):
  how mail reaches a room on another machine.
- [remote-mode-acceptance.md](remote-mode-acceptance.md): the live
  acceptance record for remote mode, with the keepalive measurements.
- [remote-harness.md](remote-harness.md): the `remote` harness kind is one
  harness that runs over ssh and tmux with no daemon on the other end; remote
  mode runs the whole room, its files and its review on a paired skeind.
