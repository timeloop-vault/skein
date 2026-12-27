# app/src/hosts

Remote skeind hosts in the UI: Settings > Hosts, the host list, host rooms,
offline display and the settings source for a remote daemon (#987-#990). The
Rust side is the authority; these are pure models plus thin hooks.

## Module map
- One host list: `hostsStore.ts` (plain store) + `appHostsStore.ts`, shared by
  Settings and the rooms store so they never disagree (#989). Kept fresh by
  `skein://hosts-changed` (re-list) and `skein://daemon-state` (by id).
  `useHosts.ts` adds the `hosts_*` commands.
- Rooms of a host: `hostRooms.ts` (decides load / stub / drop / forget),
  `hostRoomsRunner.ts` (does it), `roomListCache.ts`.
- Display: `hostPresence.ts` (state to live / hidden / dimmed, card wording),
  `presenceWithLoad.ts`, `offlineRoom.ts`, `hostDimming.ts`,
  `HostCardView.tsx`, `HostsStatusSeg.tsx`, `HostUiContext.tsx`.
- Remote settings: `settingsTarget.ts`, `useRemoteSettings.ts`,
  `settingsDaemon.ts`, `remoteSettingsModel.ts`, `SettingsHostSelect.tsx`.
- Daemon links (#1110): `peerLinksStore.ts` + `appPeerLinksStore.ts` (this
  computer's `peers.list` plus each connected host's), `linkModel.ts` (the row
  and its controls), `HostLink.tsx` + `RoomsRow.tsx` (the card's rows; turning a rooms
  switch on is always confirmed, off is immediate), `peersChanged.ts` + `usePeersChangedNotices.ts` (notices).
- `workspaces.ts`, `useHostWorkspaceRoot.ts` (#990): the `workspaces_*`
  wrappers.

## Offline rooms (#989)
- `isOfflineRoom` (`offlineRoom.ts`) is the one rule: no command and no read
  (sign-off, status, branch, cwd) for a stub room.
- A connected host is `live` only once this connection's rooms are loaded;
  until then drawing them live would show empty rooms to act on.
- A disabled host is hidden (cache kept), not dimmed; `hostPresence.ts` is the
  one place that decides it.
- The cache (`skein:hostRooms:<daemonId>`) holds `{id, name, repoRoot?}` only,
  written from live rooms: no harnesses, status, sign-off or paths, so nothing
  stale or sensitive rests on disk. Parsing drops any other field.
- Reload on every new connection `generation`: a new daemon process restarts
  its event seq, which the old watermark would drop. Retries 1, 2, 5 s, then
  every 5 s.
- A host failure never touches the local load's retry card or #167 state.
- A dimmed room shows a card in the harness column (nothing mounts under it);
  the raw state message is `HostCard.detail`, its own muted line. A stub has no
  folder to judge: check this before any folder or repo gate.

## Settings for a remote daemon (#987)
- A remote target never touches App-level state or the local mirror stores
  (`envProfileStore`, `context*Store`). Each result is tagged with its daemon,
  so a late one is never shown after the selection moved.
- Panel commands name the daemon through `useSettingsInvoke`; a local target
  sends no `daemon` key. The branch template and `default_agents_import` stay
  local.
- Default agents lists a remote host's agents at its workspace root
  (`useHostWorkspaceRoot`, #990): the daemon answers a remote client's agent
  listing only under that root or a room folder. No root: the panel says they
  cannot be listed. The local active room's folder is never sent.

## Smaller rules
- Daemon links: this computer is linked to a host iff its own list has a
  `dialed` entry. An `accepted` entry with state `refused` is a dead
  credential, not a link. A rooms switch reads every other entry for the
  peer, dialed or accepted (`setRooms` sets both), so it can show without a
  dialed link. A change to a peer's label or reason is plain text.
- Pairing form: the code is single-use. Keep it only for errors raised before it
  left this device; clear it on any other error.
- `hostVersion.ts` (#1079): "this app's version" is the local daemon's build
  (`getVersion()` is a placeholder in dev/local builds). Only plain X.Y.Z is
  ordered; other builds read "unknown".
- Badge (`hostBadge.ts`, #988): on top-row room and group tabs of a non-local
  daemon, not second-row tabs; none while the local id is unknown.
- Devices list (`HostDevices.tsx`, #988): connected hosts only. Revoking this
  app's own device drops the connection, so that failing call is not an error.
- Pairing and connection design: `docs/skeind-p3-design.md`, "Slice 12 as
  built (#987)" and "Slice 14 as built (#989)"; `docs/remote-mode.md`.
