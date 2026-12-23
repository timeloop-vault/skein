// Harness/room creation, extracted out of App.tsx (#19) — pure move,
// no behaviour change. Owns the two creation entry points (pickHarness
// off the + harness menu, createRoom off New room), the shared
// claimedSessionIds bookkeeping both lean on, the opencode
// sqlite-poll capture fallback, and the Mod+E Files-harness toggle
// (with its own "where did I come from" / in-flight-creation refs).
// #758 batch 3: the harness and room writes are daemon commands
// (requestAddHarness / requestCreateRoom); records reach state on
// rooms-changed, with no local write and no optimistic echo.
// App.tsx calls this at the point `createHarnessInRoom` used to start
// and destructures the return value the same way it does
// `useRoomsStore`.
//
// #459: the record building (harnessCreation.ts) and the opencode
// capture poll (opencodeCapture.ts) live in their own modules; this
// file is the React wiring around them. The post-spawn write-backs
// (setHarnessSessionId and friends) live in useHarnessWriteBacks.ts.

import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { useRef } from "react";
import { prepareOrThrow, reportActionFailure } from "./argvFailure.ts";
import { reportUserCreationFailure } from "./creationFailure.ts";
import { type CreateRoomOptions, runRoomCreation } from "./creationOutcome.ts";
import {
	daemonOfRoom,
	type HarnessKey,
	harnessKey,
	type RoomKey,
	roomKey,
	splitRoomKey,
} from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { harnessFreshCmd } from "./harnessArgvApi.ts";
import {
	buildHarness,
	buildRoom,
	type CreateHarnessResult,
	type CreateRoomResult,
	claimedSessionIdsOf,
	harnessDisplayName,
	newId,
	resolveAgentName,
	roomCreated,
} from "./harnessCreation.ts";
import { requestAddHarness } from "./harnessLifecycleCommands.ts";
import type { HostPresenceOf } from "./hosts/offlineRoom.ts";
import { localDaemonId } from "./localDaemon.ts";
import type { CreateRoomArgs } from "./NewRoomDialog.tsx";
import { captureOpencodeSessionId } from "./opencodeCapture.ts";
import { buildRemoteSpec, type RemoteInput } from "./remoteCmd.ts";
import { pendingSessionIds } from "./reportedSessions.ts";
import { requestedActive } from "./requestedActiveHarness.ts";
import { createTargetDaemon } from "./roomCreateTarget.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import { requestCreateRoom, requestCreateRoomOnce } from "./roomLifecycleCommands.ts";
import { defaultRoomName } from "./roomName.ts";
import type { HarnessKind, Room, WireRoom } from "./types.ts";
import { useHarnessWriteBacks } from "./useHarnessWriteBacks.ts";
import { waitForHarness } from "./waitForHarness.ts";

export type { CreateHarnessResult, CreateRoomResult };

export function useHarnessCreation(
	roomsRef: MutableRefObject<Room[]>,
	switchRoom: (key: RoomKey) => void,
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>,
	defaultCwd: string,
	showPicker: RoomKey | null,
	setShowPicker: Dispatch<SetStateAction<RoomKey | null>>,
	setShowNewRoom: Dispatch<SetStateAction<boolean>>,
	switchHarnessInRoom: (room: RoomKey, harness: HarnessKey) => void,
	hostPresenceOf: HostPresenceOf,
) {
	const writeBacks = useHarnessWriteBacks();
	const { setHarnessSessionId } = writeBacks;
	// #49 phase A: per room, the last PTY harness the user was on
	// before Mod+E jumped to a Files harness — so Mod+E toggles back
	// to where they came from, not just "the first terminal".
	const lastPtyHarnessRef = useRef(new Map<RoomKey, HarnessKey>());
	// Harness creations in flight, keyed `kind:roomKey` (Mod+E latch, #873/#875).
	const creatingByKindRef = useRef(new Map<string, Promise<HarnessKey | undefined>>());

	// A rejected daemon argv call on a user-driven creation: a toast, and
	// nothing was created. See creationFailure.ts.
	const reportCreationFailure = (action: string, err: unknown, room?: RoomKey | "") =>
		reportUserCreationFailure(roomsRef.current, room ?? activeRoomIdRef.current, action, err);

	// All session ids any harness has already captured. captureOpencode
	// excludes these so a fresh capture can't claim someone else's id
	// when two opencode harnesses race in the same cwd.
	const claimedSessionIds = (): Set<string> =>
		// #755: a just-reported id is in no record until its rooms-changed lands.
		new Set([...claimedSessionIdsOf(roomsRef.current), ...pendingSessionIds()]);

	// #49 phase A: harness creation, callable from both the + harness
	// menu (pickHarness) and the Mod+E files jump. Kind-specific setup
	// branches on capabilities — `files` is a surface, not a process:
	// no session id, no cmd, and it starts (and stays) idle.
	const createHarnessInRoom = async (
		targetRoom: RoomKey,
		kind: HarnessKind,
		agent?: string,
		opts?: {
			remote?: RemoteInput;
			hermesProfile?: string;
		},
	): Promise<CreateHarnessResult | undefined> => {
		const targetRecord = roomsRef.current.find((r) => r.key === targetRoom);
		if (!targetRecord) return undefined;
		const { daemon, roomId: targetRoomId } = splitRoomKey(targetRoom);
		const caps = HARNESS_KINDS[kind].capabilities;
		const agentName = resolveAgentName(kind, agent);
		const id = newId("h");
		// #568: the session name is minted from this same id, so the
		// record and its argv agree. A remote harness without a host is
		// refused rather than spawned with an empty argv.
		if (kind === "remote" && !opts?.remote) return undefined;
		const remote = opts?.remote ? buildRemoteSpec(targetRoomId, id, opts.remote) : undefined;
		const cwd = targetRecord.cwd ?? defaultCwd;
		// Computed here (off the pre-await snapshot above) rather than
		// inside the `setRooms` updater below, so the same value can be
		// returned to the caller — `open_harness` reports it back.
		const name = harnessDisplayName(kind, targetRecord.harnesses.length);
		// #730: the daemon builds the argv. It mints Claude's conversation id
		// (so the harness resumes to *this* conversation on restart),
		// resolves the Hermes profile (new Hermes harnesses run in Skein's
		// own unless told otherwise). All of it lands *before* the cmd goes into state -
		// LiveTerminal mounts the PTY synchronously off the new record.
		let cmd: string[] | undefined;
		let sessionId: string | undefined;
		let hermesProfile: string | undefined;
		if (caps.pty) {
			const fresh = await prepareOrThrow("harness_fresh_cmd", () =>
				harnessFreshCmd(
					{
						kind,
						newHarness: true,
						...(agentName ? { agent: agentName } : {}),
						...(remote ? { remote } : {}),
						...(opts?.hermesProfile ? { hermesProfile: opts.hermesProfile } : {}),
					},
					daemon,
				),
			);
			if (kind === "remote" && fresh.cmd.length === 0) return undefined;
			cmd = fresh.cmd;
			sessionId = fresh.sessionId ?? undefined;
			hermesProfile = fresh.hermesProfile ?? undefined;
		}
		const newH = buildHarness({
			id,
			kind,
			name,
			cwd,
			cmd,
			sessionId,
			agentName,
			hermesProfile,
			remote,
		});
		// #758 batch 3: the daemon adds the harness (and activates it); it
		// reaches state on rooms-changed, with no local write. A refusal
		// rejects. rooms-changed is not ordered against the reply, so wait
		// (bounded) for the record before callers use the id.
		await requestAddHarness(targetRoom, newH, true);
		// Phase 2b: kick off async capture for opencode harnesses. The
		// snapshot has to happen *before* opencode writes its session
		// row, which it doesn't do until LiveTerminal mounts and spawns
		// the binary — fine to fire-and-forget here, the React render
		// cycle keeps us ahead of the spawn.
		//
		// Epic #50 L2c-2: this is the sqlite-poll *fallback*. The
		// primary path is the SSE adapter capturing `session.created`
		// (wired in LiveTerminal). If the adapter beats this poll,
		// `setHarnessSessionId` is idempotent — the second write sees
		// `sessionId` already populated and the diff lookup in
		// `captureOpencodeSessionId` excludes it via `claimedSessionIds`.
		if (kind === "opencode") {
			void captureOpencodeSessionId(daemon, cwd, claimedSessionIds, (captured) => {
				setHarnessSessionId(targetRoom, harnessKey(daemon, id), captured);
			});
		}
		if (!(await waitForHarness(() => roomsRef.current, targetRoom, harnessKey(daemon, id)))) {
			console.warn("[skein] added harness never reached state:", id);
			reportActionFailure(
				"add the harness",
				"the new harness did not appear in time",
				roomsRef.current.find((r) => r.key === targetRoom),
			);
			return undefined;
		}
		return { harnessId: id, kind, agent: agentName ?? null, name };
	};

	const pickHarness = (
		kind: HarnessKind,
		agent?: string,
		remote?: RemoteInput,
		hermesProfile?: string,
	) => {
		const targetRoom = showPicker;
		setShowPicker(null);
		if (!targetRoom) return;
		void createHarnessInRoom(targetRoom, kind, agent, {
			...(remote ? { remote } : {}),
			...(hermesProfile ? { hermesProfile } : {}),
		}).catch((err: unknown) => reportCreationFailure("add the harness", err, targetRoom));
	};

	// Creates the room's Files harness, one at a time per room. The
	// synchronous latch matters: Mod+E key-repeats faster than a React
	// commit under load — without it a held key creates duplicates. A
	// second caller (#873's open-in-files) shares the in-flight creation.
	const ensureHarnessOfKind = (
		rid: RoomKey,
		kind: HarnessKind,
	): Promise<HarnessKey | undefined> => {
		const key = `${kind}:${rid}`;
		const inFlight = creatingByKindRef.current.get(key);
		if (inFlight) return inFlight;
		const p = createHarnessInRoom(rid, kind)
			.then((res) => (res ? harnessKey(daemonOfRoom(rid), res.harnessId) : undefined))
			.catch((err: unknown) => {
				reportCreationFailure("add the harness", err, rid);
				return undefined;
			})
			.finally(() => {
				creatingByKindRef.current.delete(key);
			});
		creatingByKindRef.current.set(key, p);
		return p;
	};
	const ensureFilesHarness = (rid: RoomKey) => ensureHarnessOfKind(rid, "files");
	// #875: the design harness a terminal path click opens an .html file in.
	const ensureDesignHarness = (rid: RoomKey) => ensureHarnessOfKind(rid, "design");

	// #49 phase A: Mod+E = jump to the room's Files harness (creating
	// one if none exists — decided on the epic) ⇄ back to the PTY
	// harness the user came from. Reads through refs so the []-dep'd
	// keydown dispatcher can call it.
	const toggleFilesHarness = () => {
		const rid = activeRoomIdRef.current;
		if (!rid) return;
		const r = roomsRef.current.find((x) => x.key === rid);
		if (!r) return;
		// The picker pane hides every body — a jump would succeed
		// invisibly behind it. Dismiss it so the result is seen.
		setShowPicker(null);
		const activeH = r.harnesses.find(
			(h) => h.key === requestedActive.effectiveActive(r, Date.now()),
		);
		if (activeH && !HARNESS_KINDS[activeH.kind].capabilities.pty) {
			// On a Files harness: bounce back to where the user came
			// from (falls back to the room's first PTY harness when the
			// remembered one is gone or the jump was never recorded).
			// Deliberately not gated on cwd — bouncing out never needs one.
			const backId = lastPtyHarnessRef.current.get(rid);
			const back =
				(backId ? r.harnesses.find((h) => h.key === backId) : undefined) ??
				r.harnesses.find((h) => HARNESS_KINDS[h.kind].capabilities.pty);
			if (back) switchHarnessInRoom(rid, back.key);
			return;
		}
		if (!r.cwd) return; // creating/jumping to Files needs a folder
		if (activeH) lastPtyHarnessRef.current.set(rid, activeH.key);
		const files = r.harnesses.find((h) => !HARNESS_KINDS[h.kind].capabilities.pty);
		if (files) {
			switchHarnessInRoom(rid, files.key);
			return;
		}
		void ensureFilesHarness(rid);
	};

	// Returns the new room's identifying fields, not just the id
	// (`sessionId` for an opencode room isn't settled until the async
	// capture below lands).
	// `background` (#449): a pending room, whose dialog is long closed (and may
	// be open again for another) and whose focus pendingView decides.
	const createRoom = async (
		{
			cwd,
			task,
			harness,
			agent,
			hermesProfile: profileArg,
			branch,
			repoRoot,
			fromLocalFolder,
			daemon: chosen,
		}: CreateRoomArgs,
		{ background = false, ids, retry = false }: CreateRoomOptions = {},
	): Promise<CreateRoomResult & { roomKey: RoomKey }> => {
		const sid = ids?.roomId ?? newId("s");
		const hid = ids?.harnessId ?? newId("h");
		// The form's own target (#990) when it names one; otherwise #986: the
		// active room's daemon, else the local one; #991: a folder opened
		// from outside is always the local daemon's.
		const daemon =
			chosen ??
			createTargetDaemon(
				activeRoomIdRef.current,
				localDaemonId(),
				fromLocalFolder === true,
				hostPresenceOf,
			);
		// Display name from the trailing path component — `D:\code\skein`
		// → `skein`. Cosmetic; the actual cwd is what spawns use. #241:
		// also the room's initial `name` (no "local · " prefix) — the user
		// can rename it afterwards; this only sets the default.
		const folderName = defaultRoomName(cwd);
		// Repo / branch are only set for git-backed rooms (chapter 6
		// phase 3). For non-git rooms the tab subtext shows just the
		// folder name and LiveStatus is replaced by a placeholder.
		const startCaps = HARNESS_KINDS[harness].capabilities;
		// Same gate as `createHarnessInRoom`: a kind that does not take
		// `--agent` never carries a name onto its record.
		const agentName = resolveAgentName(harness, agent);
		// #730: argv, Claude's session id and the Hermes
		// profile all come from the daemon, before the record exists.
		const fresh = startCaps.pty
			? await prepareOrThrow("harness_fresh_cmd", () =>
					harnessFreshCmd(
						{
							kind: harness,
							newHarness: true,
							...(agentName ? { agent: agentName } : {}),
							...(profileArg ? { hermesProfile: profileArg } : {}),
						},
						daemon,
					),
				)
			: undefined;
		const sessionId = fresh?.sessionId ?? undefined;
		const hermesProfile = fresh?.hermesProfile ?? undefined;
		const newRoom: WireRoom = buildRoom({
			roomId: sid,
			harness: buildHarness({
				id: hid,
				kind: harness,
				name: "main",
				cwd,
				cmd: fresh?.cmd,
				sessionId,
				agentName,
				hermesProfile,
			}),
			cwd,
			task,
			branch,
			repoRoot,
			folderName,
		});
		// #758 batch 2: the daemon creates the room; it reaches state on
		// rooms-changed. A refusal rejects like a failed prepare above.
		await (retry ? requestCreateRoomOnce : requestCreateRoom)(daemon, newRoom);
		const key = roomKey(daemon, sid);
		if (background) {
			// Bounded; so the room is in state when its placeholder goes.
			await waitForHarness(() => roomsRef.current, key, harnessKey(daemon, hid));
		} else {
			switchRoom(key);
			setShowNewRoom(false);
		}
		// Phase 2b sqlite-poll fallback (see pickHarness comment for
		// the relationship with L2c-2's SSE capture).
		if (harness === "opencode") {
			void captureOpencodeSessionId(daemon, cwd, claimedSessionIds, (captured) => {
				setHarnessSessionId(roomKey(daemon, sid), harnessKey(daemon, hid), captured);
			});
		}
		// Claude's session id is pre-allocated above and settled by
		// construction; opencode's isn't captured until the async poll/SSE
		// race above resolves, well after this function returns.
		const made = { roomId: sid, folderName, cwd, branch, harnessId: hid };
		return { ...roomCreated({ ...made, kind: harness, agentName, sessionId }), roomKey: key };
	};

	// The New Room dialog awaits the outcome to clear its busy flag.
	const createRoomForUser = (args: CreateRoomArgs, opts?: CreateRoomOptions) =>
		runRoomCreation(
			() => createRoom(args, opts),
			// A pending room reports its own failure (#449): no room, log only.
			(err) => reportCreationFailure("create the room", err, opts?.background ? "" : undefined),
		);

	return {
		claimedSessionIds,
		writeBacks,
		createHarnessInRoom,
		pickHarness,
		toggleFilesHarness,
		ensureFilesHarness,
		ensureDesignHarness,
		createRoom,
		createRoomForUser,
	};
}
