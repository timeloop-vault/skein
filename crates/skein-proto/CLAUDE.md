# skein-proto

Wire types that skeind and its clients share (#580, epic #575). Pure data, serde only, no tokio
and no server behaviour (defaulting, validation and storage stay in skein-daemon).

## Where things are

- Records and changes: `rooms.rs` (Room, Harness), `room_commands.rs` (`RoomCommand`, #756),
  `room_mutations.rs` (`RoomsChanged` events, #729), `harness_log.rs`, `resume.rs`.
- `request/`: `Request`, one enum per command group in its own file (#794). A new group is a
  file here, a dispatch module in skein-daemon and one match arm. A daemon-crate argument type
  travels as `serde_json::Value`.
- `wire/`: 9-byte frame header and `FrameKind`, `Hello`/`HelloReply`, response envelope
  (`encode_response`/`decode_response`, not `Reply`'s serde form), endpoint, `stream.rs`
  (#796), `client_call.rs` (calls the daemon makes of a client, #797).
- `structured.rs`, `harness_update/` (`HarnessUpdate`, tagged `sessionUpdate`: ACP's variant
  names plus Skein's own and `unknown {tag, raw}`, #938/#939), `streams.rs`, `events.rs`
  (event seq, #757), `peer.rs`/`peers.rs` (daemon links, #1107), `design_fetch.rs`,
  `devices.rs`, `accept.rs`, `telemetry.rs`, `plan_usage.rs`, `folder_trust.rs`, `workspaces.rs`.

## Rules

- Golden tests pin the wire form. Changing it bumps `PROTO_VERSION` (`lib.rs`); the hello is an
  exact match. A change that no release has carried may join the current number (#1107, #1120,
  #963 joined 17).
- A bump strands paired remote hosts until each runs `skeind update`, so the release notes must
  say so (`docs/remote-mode.md`, "Release-notes rule").
- The version is read in two steps (only `protoVersion` first), so a mismatch can be named
  whatever else changed. The frame header and kinds `0x01`/`0x02` are frozen; an unknown kind is
  a protocol error, so adding one needs a bump.
- `RemoteEndpoint`'s token is redacted in `Debug`; the endpoint is never serialized (#980).

## Persisted Room and Harness records

- The `rooms.rs` structs are what the daemon stores as JSON, one row per room.
- **Every field added after v0.2.5 MUST be `#[serde(default)]` or `Option`** (#167): a required
  field makes old rows unparseable and they are quarantined.
- No catch-all: a field only the frontend knows is **silently dropped on save**, so add it here.
  The daemon's patch key lists need it too
  (`crates/skein-daemon/src/room_store/CLAUDE.md`, "Adding a field").

## Protocol versions

| Version | What it added |
| --- | --- |
| 1 | first hello and frames (#795) |
| 2 | stream and sync-request frame kinds, event subscription (#796) |
| 3 | `daemon` group: status, stop (#798) |
| 4 | client-call frame kinds (#797) |
| 5 | `rooms` request `list`, every stored room (#800) |
| 6 | `perfSpans` request (#892, in #898) |
| 7 | `plan_usage` request (#900) |
| 8 | `structured` requests, `Harness.frontEnd` (#937) |
| 9 | `structured` attach/detach, Structured stream kind, `HarnessUpdate` (#938) |
| 10 | room commands StartShell, SetShellClaim, ReleaseShellClaim, DeleteRoom, SetRoomRetired, RepointRoom, RenameHarness, SetActiveHarness (#758) |
| 11 | `structured` setConfigOption, `config_option_update` (#947) |
| 12 | `Harness.lastSize`, `Room.gate`, `rooms` recheckGate and confirmSameRepo, `skein://harness-started` (#842); removed `rooms` `apply` and ensure's `run_shell` (#970) |
| 13 | `daemonId`/`hostName` in the hello reply, `workspaces` group: list, browse (#976, #981) |
| 14 | `devices` group: openPairing, list, revoke; pairing string `skeinpair1.<code>.<key hash>` (#977) |
| 15 | `fs` resolvePaths and pathInRoom (#991) |
| 16 | `design` fetch: meta + 1 MiB chunk as bytes (#992) |
| 17 | `telemetry` rollup (#344); daemon links: `peer`/`peers` groups, `ClientKind::Daemon`, `Capability::Peer`, `Hello.daemonId`, `Refused.code`, `daemonId` on createdBy/closedBy (#1107); folderTrust, folderTrustAccept (#1120); `Harness.sessionOptions` (#963); trustedFolders, trustedFolderRemove (#1134) |
| 18 | `structured` questions (`harnessId` optional: absent = every harness), questionAnswer (by `questionId`); `PendingQuestion` (daemon-made `id`, `harnessId`, `roomId`); `question_request`, `question_resolved` (`id`, `outcome`), `form_declined` updates (#1169); delivery `sendPrompt.images` (`PromptImage`), `size` on the image content block (#1170) |
| 19 | `accept` group: status, set, localInfo, `AcceptStatus.appConnected` (#1210); `skein://accept-changed`, `skein://device-paired` (#1208); `os` (`HostOs`) on the hello reply, optional (#1209); `DeviceEntry.kind`, optional (#1210) |

No bump: `PairRequest`/`PairResponse`, the bodies of `POST /pair` (#979), and
`Endpoint::Remote` (#980).
