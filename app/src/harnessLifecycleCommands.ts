// #758 batch 3: builders and requests for the harness lifecycle intents
// (crates/skein-proto/src/room_commands.rs). Pure builders, plus `request*`
// helpers that send one batch through `executeRoomCommands`.

import { type HarnessKey, type RoomKey, splitHarnessKey, splitRoomKey } from "./daemonKeys.ts";
import { type RequestedActiveHarness, requestedActive } from "./requestedActiveHarness.ts";
import {
	type CommandDeps,
	defaultCommandDeps,
	executeRoomCommands,
	type RoomCommand,
} from "./roomCommands.ts";
import type { Room, WireHarness } from "./types.ts";

export const addHarnessCommand = (
	roomId: string,
	harness: WireHarness,
	activate: boolean,
): RoomCommand => ({ type: "addHarness", roomId, harness, activate });

export const closeHarnessCommand = (roomId: string, harnessId: string): RoomCommand => ({
	type: "closeHarness",
	roomId,
	harnessId,
});

export const renameHarnessCommand = (
	roomId: string,
	harnessId: string,
	name: string,
): RoomCommand => ({ type: "renameHarness", roomId, harnessId, name });

export const reorderHarnessesCommand = (roomId: string, harnessIds: string[]): RoomCommand => ({
	type: "reorderHarnesses",
	roomId,
	harnessIds,
});

/** #758 batch 4: the daemon owns `activeHarnessId`; it refuses `unknown_harness`
 *  for a harness that is gone, so a switch to a closed one changes nothing. */
export const setActiveHarnessCommand = (roomId: string, harnessId: string): RoomCommand => ({
	type: "setActiveHarness",
	roomId,
	harnessId,
});

export const requestSetActiveHarness = (
	room: RoomKey,
	harness: HarnessKey,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[setActiveHarnessCommand(roomId, splitHarnessKey(harness).harnessId)],
		deps,
	);
};

export interface SwitchOpts {
	/** The requested-harness memory (default: the webview's one). */
	memory?: RequestedActiveHarness;
	now?: () => number;
	/** Called after a refusal or failure, once the memory is cleared. */
	onRefused?: (room: RoomKey) => void;
}

/** The switch the views make: no write, no echo; `activeHarnessId` follows
 *  rooms-changed. Skips a harness the room already has (or has just been
 *  asked to make) active: the comparison is against the requested-harness
 *  memory first, so A -> B -> A before the event sends both. A refusal
 *  (`unknown_harness`: closing or closed) is logged, never thrown. */
export function switchActiveHarness(
	rooms: readonly Room[],
	roomKey: RoomKey,
	harnessKey: HarnessKey,
	deps: CommandDeps = defaultCommandDeps,
	opts: SwitchOpts = {},
): Promise<void> {
	const memory = opts.memory ?? requestedActive;
	const now = opts.now ?? Date.now;
	const room = rooms.find((r) => r.key === roomKey);
	if (room && memory.effectiveActive(room, now()) === harnessKey) {
		return Promise.resolve();
	}
	memory.note(roomKey, harnessKey, now());
	return requestSetActiveHarness(roomKey, harnessKey, deps).catch((err: unknown) => {
		memory.clear(roomKey, harnessKey);
		console.warn("[skein] set active harness refused:", err);
		opts.onRefused?.(roomKey);
	});
}

export const requestAddHarness = (
	room: RoomKey,
	harness: WireHarness,
	activate: boolean,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(daemon, [addHarnessCommand(roomId, harness, activate)], deps);
};

export const requestCloseHarness = (
	room: RoomKey,
	harness: HarnessKey,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[closeHarnessCommand(roomId, splitHarnessKey(harness).harnessId)],
		deps,
	);
};

export const requestRenameHarness = (
	room: RoomKey,
	harness: HarnessKey,
	name: string,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[renameHarnessCommand(roomId, splitHarnessKey(harness).harnessId, name)],
		deps,
	);
};

/** `harnessIds` are the bare ids of the room's harnesses, in the new order. */
export const requestReorderHarnesses = (
	room: RoomKey,
	harnessIds: string[],
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(daemon, [reorderHarnessesCommand(roomId, harnessIds)], deps);
};
