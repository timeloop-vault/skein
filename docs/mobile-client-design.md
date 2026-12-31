# Mobile client: decisions for Android first (#1172)

Status: design, nothing built. M1 to M12 below were decided by Stefan on
2026-12-28, except M10, which is deferred to #1187, and so were the
points under "Smaller decisions". The rest is proposed and not put to
the user (see "Proposed decisions not put to the user").

Issue: #1172. Epic: #1171. Scope and acceptance of the client: #589
(phase 6 of #575). Remote mode: [remote-mode.md](remote-mode.md) and
[skeind-p3-design.md](skeind-p3-design.md) ("P3"). Approvals and push:
[skeind-p4-design.md](skeind-p4-design.md) ("P4", #587). Structured
mode: [structured-mode.md](structured-mode.md); question dialogs there
are #1169.

Wording changed 2026-12-31 (#1218): "host" meaning the computer whose
skeind the client reaches now reads "computer", because there is no
separate kind of host machine in
[skeind-one-per-machine-design.md](skeind-one-per-machine-design.md)
("one skeind per machine", not built). Text of a decision that changed
is kept, with a "Changed" marker under it.

The phone client lets the user check on rooms and answer waiting agents
away from the desk. It is a second client of the same daemons the
desktop app talks to. This doc records what was decided, why, what was
rejected, and what each decision costs the other issues of the epic.

## The picture

```mermaid
flowchart LR
    subgraph phone["Android phone"]
        ui["Compose screens"]
        ffi["skein-mobile-ffi (UniFFI)"]
        core["Rust core: skein-client, skein-proto, skein-ui-model"]
        ntfyapp["ntfy app"]
        ui --> ffi --> core
    end
    subgraph compA["Computer A"]
        da["skeind"]
    end
    subgraph compB["Computer B"]
        db["skeind"]
    end
    ntfy["ntfy server the user chose"]
    core -- "1 pinned TLS + WebSocket, mobile device token" --> da
    core -- "1" --> db
    da -- "2 push: names and a link" --> ntfy
    db -- "2" --> ntfy
    ntfy -- "3" --> ntfyapp
    ntfyapp -- "4 tap opens the link" --> ui
```

How the phone, the computers, the shared Rust core and the push route fit
together. Renders M2, M3, M5, M7, M8 and M11 below; the text is
authoritative.

1. The app connects straight to the skeind of each paired computer over
   pinned-key TLS and WebSocket, with a device token that was paired as
   mobile (M5, M7). That computer must have accept connections on, a
   setting that is off by default (one skeind per machine, O8; not
   built). The connecting code is the same Rust the desktop uses (M2,
   M3). There is no server between the phone and a computer.
2. When a harness waits and nobody answers, the skeind that holds the
   harness sends a push to the ntfy server the user configured. The push
   holds names and a link, never tool input or question text (M8, M11).
3. The ntfy app on the phone receives it and draws the notification.
4. A tap opens the Skein app through the link. The app reads the
   approval or question from the computer over connection 1 and answers
   there. A push never answers.

## Goals and non-goals

Goals:

- See the rooms of every paired computer and each room's feed.
- Send a message to a harness.
- Answer approvals and an agent's multiple-choice questions for
  structured-mode harnesses, and hear about them through a push.
- Look at a terminal without being able to type into it.
- Later slice: sign off a reviewed commit with the diff in view (M6).
- Nothing goes through a central unit run by the project (M8).

Non-goals:

- Git mutations on any client (D9 on #52).
- Editing files, writing review comments, accepting or rejecting hunks.
- Running a daemon on the phone. Terminal input from the phone.
- Answering approvals or questions of a terminal-mode harness (M11).
- FCM, APNs, a relay service.
- A shared component library across clients. The GPUI rewrite (#1187).

## Decisions

Each of M1 to M12 was asked of Stefan in the room for #1172 on
2026-12-28. M1 to M10 are the epic's proposals (#1171); M11 and M12 were
added during the design. The standing decisions this doc relies on:

- A device token is a full login on the computer (P3 D1,
  `docs/skeind-p3-design.md:67`). M5 does not change this.
- A pairing can be opened only from a shell on the host (P3 D11,
  `docs/skeind-p3-design.md:301`).
  **Changed 2026-12-31 (one skeind per machine, O12):** once built,
  pairing opens only from a local client: a button in the app or
  `skeind pair` in a shell. Reason: a computer with the app needs no
  shell to pair.
- A push links, it does not answer (P4 D5). For a terminal Claude
  approval a client gets allow once or deny, never "always allow" (P4
  D6). A remote device may pick only once-kind options of a structured
  dialog (P4 D10).
- Skein performs no git mutations (D9 on #52).

### M1. Same repository

Decided by Stefan, 2026-12-28.

**Decision.** The Android app lives in this repository, under
`clients/android/`.

**Reason.** `skein-proto` binds every client to the daemon. One room can
then change the wire types, the daemon and the phone together.

**Rejected.**
- A new repository depending on the crates by git revision: every wire
  change needs two rooms and two pull requests.

**Consequences.**
- Path-scoped pre-commit gates, and Android steps that are skipped when
  no SDK is installed (#1178).

### M2. Kotlin and Compose over the Rust core through UniFFI

Decided by Stefan, 2026-12-28. Answers #589's open question "Native app
vs web client": native.

**Decision.** Screens in Kotlin and Jetpack Compose. Connecting,
pairing, wire types and view logic are Rust, reached through a new
`skein-mobile-ffi` crate built with UniFFI and cargo-ndk.

**Reason.** `skein-client` already holds the connecting side and has no
`skein-daemon` dependency. UniFFI with Compose ships in Firefox,
Bitwarden and Element X (see "What was checked").

**Rejected.**
- Tauri mobile. Pinning the key from Rust would be possible there; it is
  rejected because it keeps React alive for one more client and the
  desktop UI is not laid out for a phone.
- A web client or PWA. A browser has no way to pin a self-signed key for
  a WebSocket, so it would need a CA certificate or a manual trust step
  per computer.

**Consequences.**
- `skein-mobile-ffi` is a real facade, not a re-export. The public API
  of `skein-client` is tokio futures and receivers over a large
  `Request` enum with JSON values (`crates/skein-client/src/client.rs`),
  which UniFFI cannot export as is. The facade owns a tokio runtime,
  offers typed calls for the mobile set, delivers events through a
  foreign trait, and has its own cancel call (UniFFI has no
  cancellation).
- UniFFI scaffolding emits unsafe items, so the crate needs its own
  `[lints]` table, like the other crates that allow unsafe.
- Storage is the caller's: `skein-client` reads and writes no file or
  keychain. The phone keeps token, key hash and address itself (M12).
- No Android build of the crates has been made. #1179 proves it first.

### M3. Tokens and view logic are shared, components are not

Decided by Stefan, 2026-12-28.

**Decision.** Shared: the palette, from one source with generated
outputs per platform (#1173), and view logic in Rust (#1174): phase to
status, feed rows, the room list across computers, pending approvals and
questions. The connection supervisor is shared Rust too. Components and
layout are written per client.

**Reason.** The feed row rules are where most shipped regressions have
lived; they should exist once. A component kit across React and Compose
would decide the GPUI question by the back door.

**Rejected.**
- Tokens only, with view logic written again in Kotlin.
- A shared component library.

**Consequences.**
- Reconnect, backoff, resubscribe and replay-gap handling live in the
  desktop shell today (`app/src-tauri/src/daemon_conn/`, about 2,600
  lines without its tests, and `app/src-tauri/src/socket_events.rs`),
  not in `skein-client`. The phone needs the same behaviour, so it moves
  to a shared crate (see "Smaller decisions"). #1181 and #1174 name
  resume and gaps on the phone; no issue owned moving the supervisor. It
  gets a new issue that #1179 depends on.

### M4. A mobile subset of the protocol with its own version

Decided by Stefan, 2026-12-28. Changes P3 D4 (exact match) for the
mobile client kind only.

**Decision.** The phone speaks a marked subset of the protocol, the
mobile set (see "The mobile set"). The subset has its own version
number, which rises only when something in the subset breaks. Phone and
daemon each state the lowest and highest mobile version they accept, and
each side checks, so both "old phone, newer computer" and "newer phone,
older computer" work inside the range. Desktop, tray, CLI and daemon
peers keep the exact `PROTO_VERSION` match.

**Reason.** A phone app cannot update in step with a computer, and one
phone serves several computers. `PROTO_VERSION` reached users at 1, 4,
7, 8, 14, 16 and 17 between v0.5.6 (2026-11-11) and v0.5.25
(2026-12-27); paired hosts needed `skeind update` twice in the week
after v0.5.21 first let a host be paired. Of the 16 bumps, 15 only added
to the wire; only version 12 removed something (`rooms.apply`,
`run_shell`). D4's reason, "no compatibility code for every wire
change", holds against adapters but not against a subset that only
grows.

**Rejected.**
- Keep the exact match and show "update the computer" or "update the
  app".
- A true range with per-version adapters. D4 rejected it and the reason
  stands: replies are daemon types turned into JSON, so adapters would
  reach well outside `skein-proto`.

**Consequences.**
- A new `ClientKind::Mobile` and the mobile version range in `Hello` and
  in the reply (`crates/skein-proto/src/wire/hello.rs`). Both checks
  change: `crates/skein-daemon/src/transport/hello.rs:78` and
  `crates/skein-client/src/connect.rs:120`.
- Inside the subset the daemon may only add. New things are optional
  fields or new variants.
- The phone decodes tolerantly from its first release: a catch-all on
  every enum it reads, an unknown stream item is skipped, an unknown
  event is ignored. Today one undecodable stream item closes the stream
  (`app/src-tauri/src/socket_link/forward.rs:54-67`). This cannot be
  added to installed builds later.
- Frozen fixtures of each supported mobile version, tested both ways:
  old requests decode with today's types, and today's replies, events
  and stream items decode with the old types. Without them the promise
  is a convention.
- The version gate is not a security boundary: `clientKind` is declared
  by the client. What a phone may do hangs on the kind stored at pairing
  (M5).
- Adding the kind and the range to the hello is itself a
  `PROTO_VERSION` bump, so every host needs `skeind update` once before
  a phone can connect. A daemon older than this change refuses the newer
  version with a `refused` reply
  (`crates/skein-daemon/src/transport/hello.rs:78`); only a hello with
  its exact version and an unknown `clientKind` is closed without a
  reply (`:86-92`). The phone shows both as "computer needs update".
  **Changed 2026-12-31 (one skeind per machine, O6):** once built, a
  computer with the app gets the new skeind from the app's update, and
  one without the app uses `skeind update`. Reason: where the app is
  installed, its bundled skeind is the one that runs.
- The daemon counts any `App` peer as a view client
  (`crates/skein-daemon/src/client_router/mod.rs`). A phone must not be
  one; the new kind is checked against every place that treats `App`
  specially.
- A release that changes the mobile version says so in its notes, as
  the release-notes rule does for `PROTO_VERSION`.

### M5. An enforced mobile set, with an honest promise

Decided by Stefan, 2026-12-28.

**Decision.** A device paired as mobile may use only the mobile set. The
daemon enforces it before the handler, by an allow list with no
wildcard. The kind is chosen on the host at pairing and cannot be raised
by the client. P3 D1 is unchanged: a mobile token still equals a login
on the host.

**Changed 2026-12-31 (one skeind per machine, O12):** once built, the
kind is chosen on the computer at pairing, in the app or in a shell. The
client still cannot raise it. Reason: pairing opens from any local
client, not only a shell.

**Reason.** A phone that can send a prompt and approve the dialog it
raises can have an agent run any command, including `skeind pair`, which
mints a full device that survives revoking the phone. So the set is not
a boundary against a person holding the phone, and the doc must not
promise one. It does remove every direct path that needs no agent, and
it stops a buggy or modified client.

**Rejected.**
- A full token with limits only in the app.
- The enforced set without approvals: it removes the phone's purpose,
  and agents in an auto-allow mode stay reachable by prompt.
- Calling the set a narrower login.

**Consequences.**
- What the set blocks: PTY input and resize, file reads and writes,
  spawn settings and `cmd`, room create, repoint and delete, starting
  and stopping harnesses, device list and revoke of others, peer links,
  folder trust, config options, settings.
- What it does not block: command execution through a prompted agent,
  reading secrets that appear in the feed, a terminal or an approval
  summary, prompt-driven file changes, spend.
- A mobile device's credential, the token hash and its record, is
  stored in its own table, not in `devices`. An older daemon ignores an
  unknown column and would accept the token as a full login; with the
  token hash outside `devices` it finds no such token and fails closed,
  as `peer_credentials` does
  (`crates/skein-daemon/src/db/schema.rs:505-507`).
- Event subscription is a frame, not a request, and bypasses the request
  gate (`crates/skein-daemon/src/transport/connection.rs:204-205`). A
  mobile connection needs an event filter of its own.
- There is no per-request allow list for remote devices today:
  `dispatch/remote_scope/claims.rs` classifies paths and ids. The model
  to follow is `dispatch/peer_scope/`.
- P3 says "a stolen device cannot mint devices (D11)"
  (`docs/skeind-p3-design.md:1338`). That holds for the `openPairing`
  request only; a token that can type into a shell or prompt an agent
  can run `skeind pair`. The user guide must not repeat the sentence for
  a phone.

### M6. Sign-off from a phone: yes, with the diff shown, in a later slice

Decided by Stefan, 2026-12-28. Answers #589's open question "Should a
mobile client be able to grant sign-off?". This overturns the epic's
recommendation and its non-goal.

**Decision.** The phone can give the review sign-off. It does so on a
screen that shows the diff of the room's branch against its base at the
exact commit, with the open review threads, both read-only. The sign-off
is bound to that commit, as on the desktop. This is a slice after the
five planned Android slices, not part of the first version.

**Reason.** A branch that is ready often waits only for the sign-off. A
sign-off with the diff in view is still a review.

**Rejected.**
- No sign-off from a phone (the epic's proposal).
- Sign-off in the first version.
- Writing or answering review comments from the phone.

**Consequences.**
- A new Android slice and issue. The mobile set gains the diff and
  thread reads and the sign-off request when that slice is built, not
  before; until then the daemon refuses them for a mobile device.
- The sign-off sits behind the same unlock as answering (M12).
- Agents land a branch once the sign-off covers its head. A person
  holding the unlocked phone could therefore cause a push or merge. This
  is inside what M5 already says a mobile token can do.
- #1177's "no sign-off" and the epic's non-goal change.

### M7. A QR code from `skeind pair --mobile`, confirmed on the host

Decided by Stefan, 2026-12-28. Answers #589's open question "How the
device token is delivered to the phone".

**Decision.** `skeind pair --mobile` prints a QR code and the pairing
string as text, then waits. The QR holds the host's address, the key
hash and the one-time code. The phone reads it with a scanner inside the
app, or the user pastes the string and types the address. When a device
redeems the code, the host shows its name, its network address and a
short match code that the phone shows too. The token works only after
the user answers yes on the host. Pairing still opens only from a shell
on the host (D11).

**Changed 2026-12-31 (one skeind per machine, O12, O15):** once built,
pairing can also be opened from the app on the computer, which shows the
QR code; `skeind pair --mobile` still prints it in a shell. The wait,
match code and yes are on the computer, in the app or in a shell
(#1216). The advertised address is a setting of its own beside accept
connections, which must be on (O8). Reason: a computer with the app
needs no shell, and accepting connections is a setting of its skeind.

**Reason.** The pairing string is a bearer secret: the code has 128
random bits, lasts five minutes and is single use, and whoever redeems
it first gets a token with no expiry by default
(`crates/skein-daemon/src/devices/mod.rs`). Today the owner sees only a
generic refusal when someone else was first. A QR code carries the same
secret and is far easier to capture from a photo or a shared screen, so
the capture must not be enough.

**Rejected.**
- The QR code alone (the epic's proposal).
- No QR code: typing 98 characters and the address on a phone.
- A link scheme in the QR code (`skein://pair?...`) read by the system
  camera. Android lets several apps register one scheme, so the secret
  could reach another app.

**Consequences.**
- Today's string has no address (`skeinpair1.<code>.<key hash>`,
  `crates/skeind/src/cli/mod.rs:265`). A daemon bound to a wildcard
  address does not know a reachable name, so the computer needs an
  advertised-address setting or flag.
  **Changed 2026-12-31 (one skeind per machine, O8):** it is a setting,
  a field separate from the listen address.
- About 150 bytes need a version 8 code: 57 columns by 29 rows with
  half-block characters. It does not fit an 80x24 terminal. The command
  prints the text string always and says when the window is too small.
- #1180 names the `--mobile` flag and the QR output, and #1177 the
  mobile kind at pairing. The wait, the match code, the confirm and the
  advertised address had no owning issue, and #1180 is an Android issue.
  A new issue takes the whole computer side. See "Issues".
- The in-app scanner needs the camera permission, or Google's code
  scanner where Play services exist.

### M8. Push through the ntfy app now, UnifiedPush next

Decided by Stefan, 2026-12-28, together with the rule that carries it:
everything is self-hosted, and nothing goes through a central unit.

**Decision.** The first version uses P4's ntfy notifier, extended to
questions (M11) and otherwise unchanged. The user installs the ntfy app, subscribes to the topic on an ntfy server
they chose, and a tap on the notification opens the Skein app at the
item. A follow-up issue adds UnifiedPush as a second notifier kind: the
daemon encrypts each push for the phone and the Skein app draws it.

The link uses the same scheme as the matching desktop profile (`skein`
for a release build, `skein-dev`, `skein-local`). The Android app
registers that scheme.

**Reason.** An Android app is tied to one Firebase project at build
time, and only a holder of that project's key can send to it. FCM would
therefore need a relay run by the project, or each user's own Firebase
project and own build. ntfy needs neither: with the user's own server,
Google sees nothing, and nothing of Skein's sits in the middle. It also
needs no new push transport in the daemon beyond #587.

**Rejected.**
- FCM with the key on the user's own computers: works only while every
  phone belongs to the key's owner.
- FCM or APNs through a project relay: a central unit.
- UnifiedPush from the start: Android slice 4 would wait for encrypted
  Web Push in the daemon.
- The app holding its own connection in a foreground service.
- A second link scheme for mobile, or an https link on a project
  domain.

**Consequences.**
- A second app on the phone. ntfy draws the notification, so Skein
  cannot set the lock-screen text or withdraw reliably, and the ntfy
  server can read room, harness and tool names. UnifiedPush removes all
  three.
- The app's setup note advises the user's own ntfy server with access
  control. On the public ntfy.sh server a topic that anyone may read
  sends the message body through Google's FCM.
- A daemon has one link scheme, set by the desktop app or the host
  package (`crates/skeind/src/run.rs:103`). Using the same scheme on the
  phone means P4's notifier needs no second scheme. The link holds ids
  only; another app that registered the scheme learns ids and cannot
  answer.
  **Changed 2026-12-31 (one skeind per machine, O3):** once built,
  skeind knows its link scheme from its build, whoever starts it. The
  phone still uses the matching desktop scheme. Reason: the start
  command no longer carries behaviour.
- iOS: UnifiedPush does not exist there and every route passes Apple's
  push service. #1186 decides; the rule above excludes a project relay
  there too.

### M9. A signed APK on the GitHub release

Decided by Stefan, 2026-12-28.

**Decision.** `release.yml` builds and signs an arm64 APK beside the
desktop installers (#1185). A store listing is later.

**Reason.** No store account or review while the app is in testing.

**Rejected.**
- The Play Store from the start.
- Naming F-Droid as the planned store now.

**Consequences.**
- The user allows installs from outside a store, and updates by hand or
  with a tool that follows GitHub releases.
- The signing key must be backed up: losing it means every user
  reinstalls.

### M10. The GPUI desktop

Deferred to #1187, confirmed by Stefan, 2026-12-28.

**Decision.** Tauri stays the desktop client. The GPUI spike and its go
or no-go belong to #1187. Nothing in this doc depends on the outcome.

**Reason.** A go or no-go needs the spike. The earlier no-go (#36) was
on GPUI 0.2.2.

**Rejected.**
- Recording a no-go now and closing #1187.

**Consequences.**
- `clients/desktop/` and any GPUI mapping in the action registry
  (#1175) wait for #1187.

### M11. Questions are answered from the phone; acting is structured only

Decided by Stefan, 2026-12-28, in two steps: first that the first
Android version lets the user answer an agent's multiple-choice
questions, because his director and orchestrator agents often stop on
questions; then, in the room for #1172, the scope below.

**Decision.** The first version answers approvals and questions for
structured-mode harnesses only. For a terminal-mode harness that waits,
the phone shows that it waits and says to answer at the desk; there are
no answer buttons. Listing rooms, the feed and sending a message work
for both modes. The terminal peek is for terminal-mode harnesses only;
a structured harness has no terminal. A waiting question sends a push with
the title "Question waiting" and the room and harness names, by the same
timing rule as an approval. The push never holds the question text or
the options.

**Reason.** Structured mode has an answer path: the daemon holds the
dialog and a client answers it. In terminal mode P4 gives
`AskUserQuestion` a record that is not answerable
(`docs/skeind-p4-design.md:789-792`), and answering it through the hook
is untested. The ntfy server reads and caches message bodies, which is
why P4 D3 keeps tool input out of a push; question text is the same kind
of content.

**Rejected.**
- Answering in terminal mode in the first version.
- A spike issue for the terminal hook now.
- The question's header in the push. No push for questions.
- The whole phone being structured only.

**Consequences.**
- See "Questions" for what the user gets in each mode and what the phone
  needs from #1169.
- Answering does not wait for P4's blocking Claude hook (#1099). It
  needs #1097 (the store), #1098 (structured dialogs on the store),
  #1102 (the notifier) and #1169.
- "Waiting at the desk" for a terminal-mode harness comes from the
  harness's phase, which the daemon reports today. A push for a
  terminal Claude harness exists only once #1099 creates its record,
  and for opencode and Hermes once #1100 does. The phone does not wait
  for either; such a push, when it comes, opens the same screen.
- #589's acceptance line "A push from #587 opens the pending approval
  and answering unblocks the harness" holds for structured-mode
  harnesses.
- #1169's question store sends no push. The notifier of #587 gets
  questions as a second source: a scope change for #1102 or a new
  issue.
- The epic covered approvals only. #1177 and #1183 change scope.

### M12. Unlock to answer or send

Decided by Stefan, 2026-12-28.

**Decision.** Reading works after the normal phone unlock. Answering an
approval or a question, sending a message and, later, signing off ask
for fingerprint or PIN when the last such unlock is older than a short
window.

The device token is encrypted under an Android Keystore key that is
usable only while the phone is unlocked, because the app needs the token
to connect and read. The prompt before an action is the app's own gate,
not a property of that key: one token cannot be both readable for
reading and locked for acting.

**Reason.** A mobile token equals a login on the computer (M5). The app
should not hand that to whoever picks up an unlocked phone.

**Rejected.**
- The Keystore alone, with no prompt.
- A prompt for every action.

**Consequences.**
- Part of Android slice 1 (#1180). The token is excluded from backups
  and logs, as #1180 already asks.
- The gate stops a person using the app. It does not stop a modified
  app or someone who can read the app's memory on an unlocked phone.
- The window is five minutes (see "Smaller decisions").

## What was checked

The epic's claims were checked on 2026-12-28 before the decisions. Code
claims were read, not run, unless stated.

**`skein-client` on Android.** No blocker found; no build was made.
- No `skein-daemon` dependency (`crates/skein-client/Cargo.toml`,
  `Cargo.lock`).
- TLS is rustls with the `ring` provider and a verifier that pins the
  key hash and uses no root store (`crates/skein-client/src/tls.rs`), so
  no Android trust-store or JNI setup is needed.
- `skein-pipe` is a Windows-only dependency. The Unix-socket path
  compiles on Android and is unused there.
- `skein-proto` depends only on serde and serde_json.
- Work the epic did not name: the facade and its runtime (M2), the
  supervisor (M3), storage (M12), a tracing subscriber so logs reach
  logcat, the Android target and NDK beside the pinned toolchain.

**UniFFI and cargo-ndk** (sources read 2026-12-28).
- UniFFI 0.33.0: `async fn` becomes a Kotlin `suspend` function; no
  cancellation ("We don't directly support cancellation in UniFFI"); no
  stream type, so events go through a foreign trait
  ([futures](https://github.com/mozilla/uniffi-rs/blob/main/docs/manual/src/futures.md),
  [foreign traits](https://github.com/mozilla/uniffi-rs/blob/main/docs/manual/src/foreign_traits.md)).
- cargo-ndk 4.1.2 builds arm64-v8a, armeabi-v7a, x86_64 and x86
  ([repository](https://github.com/bbqsrc/cargo-ndk)).
- In production with Compose:
  [application-services](https://github.com/mozilla/application-services),
  [Bitwarden sdk-internal](https://github.com/bitwarden/sdk-internal),
  [Element X](https://github.com/element-hq/element-x-android).
- A browser cannot pin a key for a WebSocket. The nearest API,
  WebTransport `serverCertificateHashes`, is not WebSocket
  ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/WebTransport/WebTransport)).

**The version history.** `PROTO_VERSION` at each release tag, read from
`crates/skein-proto/src/lib.rs` at the tag:

| Release | Date | Version |
| --- | --- | --- |
| v0.5.6 to v0.5.14 | 2026-11-11 to 2026-12-01 | 1 |
| v0.5.15 to v0.5.17 | 2026-12-04 to 2026-12-07 | 4 |
| v0.5.18, v0.5.19 | 2026-12-10 | 7 |
| v0.5.20 | 2026-12-11 | 8 |
| v0.5.21 | 2026-12-20 | 14 |
| v0.5.22 to v0.5.24 | 2026-12-20 to 2026-12-23 | 16 |
| v0.5.25, v0.5.26 | 2026-12-27, 2026-12-28 | 17 |

**Pairing today.** `skeind pair` prints `skeinpair1.<code>.<key hash>`.
The client connects with the key pinned and posts the code; the daemon
returns the device id and a 256-bit token and keeps only its hash
(`crates/skein-proto/src/devices.rs`,
`crates/skein-client/src/pair.rs:148`). Nothing binds the code to a
device, and skeind only logs who paired.

**ntfy** (server 2.40.0, Android app 1.26.0; sources read 2026-12-28).
- The app "uses Firebase only for the main host `ntfy.sh`, and only in
  the Google Play flavor"; for a self-hosted server it holds its own
  connection
  ([phone docs](https://github.com/binwiederhier/ntfy/blob/main/docs/subscribe/phone.md)).
- "By default ... everyone can read and write to any topic"; the cache
  default is 12 hours ([config](https://docs.ntfy.sh/config/)).
- No end-to-end encryption
  ([issue 69](https://github.com/binwiederhier/ntfy/issues/69)).
- The `Click` link is opened as an Android view intent, so a custom
  scheme opens the app that registered it. Clearing or deleting a
  message works on Android and not on Apple devices
  ([publish docs](https://github.com/binwiederhier/ntfy/blob/main/docs/publish.md)).
- UnifiedPush: the distributor hands raw bytes to the app, encrypted per
  RFC 8291, and the app draws the notification
  ([spec](https://unifiedpush.org/developers/spec/android/)).

**QR codes.** `qrcode` 0.15.0 and `fast_qr` 0.15.0 render to terminal
text. Android: "multiple apps [can] register intent filters for the same
deep link URI"
([Android docs](https://developer.android.com/privacy-and-security/risks/unsafe-use-of-deeplinks)).

## The mobile set

The requests a mobile device may make. Names are today's where they
exist. This list is the subset M4 versions and M5 enforces.

| Need | Request | State |
| --- | --- | --- |
| Rooms | `rooms.list` (not `load`, which prepares and persists) | exists |
| Feed | `harnessLog.actionsByRoom`, `actionsByHarness`, `eventsByRoom`, `contextSizes` | exists |
| Status | `phase.snapshot` and the event subscription, filtered | exists; filter is new |
| Send a message | `delivery.sendPrompt`, `delivery.gateCheck` | exists |
| Approvals | `approvals.list`, `get`, `answer`; event `skein://approval-changed` | P4, not built (#1097, #1098) |
| Questions | `structured.questions`, `structured.questionAnswer` and its count event, as #1169 designs them | not built (#1169) |
| Terminal peek | an attach-only stream, terminal-mode harnesses only | does not exist |
| Diff, threads, sign-off | review reads and the sign-off request | later slice (M6) |

Notes:

- "Send a message" is `delivery.sendPrompt` to one harness
  (`crates/skein-proto/src/request/delivery.rs`). `send_message`, the
  name #589 and #1182 use, is the agent API verb for mail between
  harnesses and is not a client request.
- The only PTY stream today is `runner.ensureRunning`
  (`crates/skein-proto/src/request/runner.rs:16`). It can start or
  restart a process, and a first viewer with a size resizes the
  terminal. The peek needs a new request that only attaches and never
  sets a size (#1184). How the phone draws the terminal, a Rust painter
  or a grid from the daemon, is #1184's choice and is recorded here
  when it is made.
- Refused for a mobile device, among others: `pty.write`, `pty.resize`,
  `phase.input`, `delivery.clientFacts`, every `fs`, `git`, `runner`,
  `devices` (except revoking itself, see "Smaller decisions"), `peers`, `notifier` and settings
  request, room writes,
  `structured.folderTrustAccept` and config options.
- The delivery gate already refuses a prompt while a dialog or question
  is open (`crates/skein-daemon/src/prompt_delivery/gate.rs`), so a
  message cannot answer a dialog.

## Questions

What the user gets:

| Harness | Approval | Question |
| --- | --- | --- |
| Structured Claude | Answer on the phone: the dialog's once-kind options | Answer on the phone, once #1169 lands |
| Terminal Claude | "Waiting at the desk", no buttons | "Waiting at the desk", no buttons |
| opencode, Hermes | "Waiting at the desk" (P4 D1) | not applicable |

"Waiting at the desk" stands for the desktop's own wording for a record
that says to answer in the terminal; the phone uses the same words. A
detached record (P4) shows the same and has no buttons.

Structured Claude does not get the question tool at all today: Skein
advertises no client capabilities
(`crates/skein-daemon/src/acp/session.rs:60`), so the adapter disables
`AskUserQuestion`. #1169 changes that and settles the wire types and
requests. This doc does not design them and names may still shift
there; #1169 is the reference. As reported by that room on 2026-12-28,
being built: a question store of its own in the daemon, separate from
permissions; the requests `structured.questions` and
`structured.questionAnswer`, where the first answer wins; a typed answer
and a decline; several questions in one call as one item; a paired
device may answer; no push and no audit row.

What the phone needs from it, and where each stands in that design:

- A way to find every waiting question of a computer after a reconnect
  or a push, since the phone has no harness view open. Met: `questions`
  without a harness id returns every open question of the computer, each
  with its harness and room, and a count event tells the phone to list
  again.
- The question's content from the request, not only from a per-harness
  stream. Met.
- An id that stays the same for the life of the question and can stand
  in a link, an address and never a credential. Met: the daemon makes
  one per question. A push link is the harness id plus that id.
- A refusal the phone can show as "already answered". Met.
- A way for #587's notifier to hear that a question opened or resolved.
  Not built there: the store publishes both in one place each, and
  #587 adds the observer (see "Issues", #1102).
- The requests and their types join the mobile set and follow its
  only-add rule (M4).

## Push: what #587's notifier needs for a phone

- Nothing new for the link scheme (M8).
- The link gains the item's id. P4 designs
  `<scheme>://room/<id>?daemon=<daemonId>&harness=<id>&approval=<aprId>`;
  a question adds its own parameter. The desktop link parser reads only
  `harness` and `daemon` today
  (`app/src-tauri/src/open_request/link.rs:76-89`).
- The notifier covers questions (M11).
- P4 delays a push by 20 seconds while an app client is connected. A
  connected phone must not count: it holds no connection in the
  background, and a phone in the hand shows the item anyway.
- An unknown or resolved id opens a notice and does nothing, as P4 says
  for every client.
- The phone cannot read the ntfy topic: P4 never returns it to a client
  and the mobile set has no `notifier` request. The setup note in the
  app tells the user to use the server and topic they set on the
  computer; P4's `notifier status` does not return them either.
- Follow-up: a UnifiedPush notifier kind (M8). It adds a request for the
  phone to register its push endpoint and key with a computer.
- A computer that sleeps or is switched off sends no push (one skeind
  per machine, O15). After a reboot skeind is back only with auto-start,
  or when the app is opened (O10, O11; not built).

Two statements in `skeind-p4-design.md` are out of date and are for #587
to correct, not this change:

- "16 to 17 in the slice that adds `approvals`": `PROTO_VERSION` is
  already 17 (`crates/skein-proto/src/lib.rs:64`).
- "skeind has no scheme today": `crates/skeind/src/run.rs:103` passes
  the link scheme to the daemon.

## What changes in remote-mode.md terms

Nothing in [remote-mode.md](remote-mode.md) is wrong today, so it is not
edited now. When the code lands, the user guide follows:

- Security model. "A device token is a full login" stays true for every
  device, a phone included. New: a device paired with `--mobile` is
  limited by the computer to a fixed set of requests. The guide says
  what that stops and that it is not a boundary against a person holding
  the phone (M5).
- Version match. Desktop apps and the computers they connect to still
  need the same protocol version. New: a phone and a computer work
  together while their mobile version ranges overlap; outside the range
  the phone says which side needs the update (M4).
- Pairing. New: `skeind pair --mobile` or the app's button, the QR
  code, the match code and the yes on the computer (M7).
- Connection states. A phone shows the same states as the desktop's
  table, plus "app needs update".
- The release-notes rule also covers a change of the mobile version.

## Screens of the first version

| # | Screen | Shows and does | #589 |
| --- | --- | --- | --- |
| 1 | Computers | Paired computers with their state; add, remove | connects with a device token |
| 2 | Pair a computer | Scan the QR code or paste; the match code | token delivery |
| 3 | Rooms | Rooms of all computers, waiting ones first | feed per room |
| 4 | Room | Feed, harness status, message box | feed; send a message |
| 5 | Waiting | Approvals and questions across computers | approval queue |
| 6 | Approval | What is asked, the options, allow or deny | answer approvals |
| 7 | Question | Single choice, multiple choice, typed answer, several questions, decline | added by M11 |
| 8 | Terminal peek | Read-only view of a terminal | read-only peek |
| 9 | About and setup | App and mobile versions, push setup note | none |

Later slice: review and sign-off (M6). Whether the iOS client gets that
slice is #1186's to say.

Against #589's acceptance: resuming from `since=<seq>` after a network
change is screens 3 and 4; a push opening the pending approval is
screens 5 and 6, for structured-mode harnesses (M11); "terminal peek
cannot send input" is screen 8 and the attach-only request.

## Threat model additions

P4's threat model stands. For a phone:

| Actor | Can do | Limit |
| --- | --- | --- |
| A person holding the unlocked phone | Read rooms and feeds; inside the unlock window also answer and send | The prompt once the window has passed (M12) |
| The same, past the prompt | Prompt agents, answer, later sign off; through an agent, anything | Revoke the device on the computer; a device minted through an agent must be revoked too |
| Someone who photographs the QR code | Redeem the code first | The token stays dead without the yes on the computer (M7) |
| The ntfy server or a reader of the topic | Read room, harness and tool names | Cannot answer; own server advised; UnifiedPush follow-up |
| A publisher on the topic | Show a misleading notification | The app opens only known ids of paired computers |
| Another app with the same link scheme | Learn ids from a tapped link | Ids are not credentials |

## Smaller decisions

Each was asked of Stefan and decided on 2026-12-28.

- **Unlock window (M12).** Five minutes. Rejected: fifteen minutes; a
  user setting from the start.
- **Sender.** A message from the phone carries no sender label and
  arrives like one typed at the desk, because `delivery.sendPrompt`
  carries only the harness and the text. Rejected: labelling it with
  the device's name, as #1182 said.
- **Self-revoke.** A mobile device may revoke itself and no other
  device, so "remove computer" in the app also ends the token on the
  computer. The daemon limits the request to the caller's own device id.
  Rejected: no device request at all.
- **Supervisor (M3).** The reconnect logic is extracted from the desktop
  shell into a shared crate; it is not written again for the phone. The
  desktop's logic has been through remote-mode acceptance. The cost is a
  refactor of working desktop code. Rejected: a second supervisor in the
  facade; leaving the choice to #1179.

## Proposed decisions not put to the user

- **a. Typed answers.** The phone supports everything #1169 supports,
  the typed answer included, because a question often needs "other".
- **b. Message target.** A message goes to one harness; "to a room" in
  #589 means the room's lead harness is preselected.
- **c. Prompt body.** For a mobile device the daemon refuses control
  characters in a prompt, because today only ESC is stripped
  (`crates/skein-daemon/src/prompt_delivery/paste.rs:16`).
- **d. Phone and the push delay.** A mobile client never counts as an
  app client for P4's 20-second rule.
- **e. ABIs.** arm64-v8a for the release, x86_64 added for the
  emulator.

## Issues

Changed scope, as text for Stefan to approve after this doc lands:

- #1171: the decision table is replaced by a link here; non-goals lose
  sign-off and gain terminal-mode answers; questions join the goal.
- #589: its three open questions are answered (M6, M2, M7); the push
  acceptance line is worded for structured mode (M11); its "Out of
  scope" line about write paths gains questions and the sign-off.
- #1176: a mobile subset with its own version, checked in both
  directions; tolerant decoding; old-version fixtures (M4).
- #1177: the set in "The mobile set"; the mobile credential in its own
  table; the event filter; questions; the honest promise; sign-off in a later
  slice (M5, M6, M11).
- #1179: a facade with its own runtime, cancel call and event trait;
  the `[lints]` table; a first Android build; blocked by the supervisor
  issue (M2, M3).
- #1180: in-app scanner, match code, unlock, the desktop's link scheme
  (M7, M8, M12).
- #1182: `delivery.sendPrompt` to a harness, not `send_message`; no
  sender label.
- #1183: answering for structured mode only; questions; once-kind
  options, not only "Allow and Deny"; blocked by #1097, #1098, #1102
  and #1169; #1099 and #1100 only add pushes for harnesses the phone
  cannot answer; no topic read from the computer (M8, M11).
- #1102: the notifier covers questions, or a new issue does (M11).
- #1184: the attach-only stream request; terminal-mode harnesses only.
- #1185: the three application ids register `skein`, `skein-dev` and
  `skein-local`.
- #1186: no project relay; the push route is decided there.

New issues:

- `skeind pair --mobile`: QR output, advertised address, wait and
  confirm, the mobile credential (M7, M5). It takes the QR output from
  #1180 and the pairing part from #1177.
  Since 2026-12-31 (one skeind per machine, O15) #1216 covers the wait,
  match and confirm step and the advertised address. The QR output and
  the mobile credential are what remains of this item.
- The connection supervisor extracted from `app/src-tauri` into a
  shared crate (M3).
- A UnifiedPush notifier kind (M8).
- Android slice 6: diff, threads and sign-off (M6).

## Not verified

- An Android build of `skein-client` and `skein-proto` with cargo-ndk.
- How a QR code in half-block characters survives ssh, tmux and the
  Windows consoles.
- Whether a prompt that starts with `!` or `/` runs a shell command or
  a slash command in Claude Code without a dialog. If it does,
  `delivery.sendPrompt` is direct command execution; M5 already assumes
  no less, but #1182 should test it.
- The routes named in M5 by which a phone reaches a full device were
  reasoned from the code, not executed.
- Whether Android 17's local-network permission covers addresses on a
  VPN overlay.
- The adapter behaviour behind #1169 was read from its source, not run.
