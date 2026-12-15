// #758 batch 3: builders and requests for the harness lifecycle intents
// (crates/skein-proto/src/room_commands.rs). Pure builders, plus `request*`
// helpers that send one batch through `executeRoomCommands`.

import { type RequestedActiveHarness, requestedActive } from "./requestedActiveHarness.ts";
import {
	type CommandDeps,
	defaultCommandDeps,
	executeRoomCommands,
	type RoomCommand,
} from "./roomCommands.ts";
import type { Harness, Room } from "./types.ts";

export const addHarnessCommand = (
	roomId: string,
	harness: Harness,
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
	roomId: string,
	harnessId: string,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([setActiveHarnessCommand(roomId, harnessId)], deps);

export interface SwitchOpts {
	/** The requested-harness memory (default: the webview's one). */
	memory?: RequestedActiveHarness;
	now?: () => number;
	/** Called after a refusal or failure, once the memory is cleared. */
	onRefused?: (roomId: string) => void;
}

/** The switch the views make: no write, no echo; `activeHarnessId` follows
 *  rooms-changed. Skips a harness the room already has (or has just been
 *  asked to make) active: the comparison is against the requested-harness
 *  memory first, so A -> B -> A before the event sends both. A refusal
 *  (`unknown_harness`: closing or closed) is logged, never thrown. */
export function switchActiveHarness(
	rooms: readonly Room[],
	roomId: string,
	harnessId: string,
	deps: CommandDeps = defaultCommandDeps,
	opts: SwitchOpts = {},
): Promise<void> {
	const memory = opts.memory ?? requestedActive;
	const now = opts.now ?? Date.now;
	const room = rooms.find((r) => r.id === roomId);
	if (room && memory.effectiveActive(room, now()) === harnessId) {
		return Promise.resolve();
	}
	memory.note(roomId, harnessId, now());
	return requestSetActiveHarness(roomId, harnessId, deps).catch((err: unknown) => {
		memory.clear(roomId, harnessId);
		console.warn("[skein] set active harness refused:", err);
		opts.onRefused?.(roomId);
	});
}

export const requestAddHarness = (
	roomId: string,
	harness: Harness,
	activate: boolean,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([addHarnessCommand(roomId, harness, activate)], deps);

export const requestCloseHarness = (
	roomId: string,
	harnessId: string,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([closeHarnessCommand(roomId, harnessId)], deps);

export const requestRenameHarness = (
	roomId: string,
	harnessId: string,
	name: string,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([renameHarnessCommand(roomId, harnessId, name)], deps);

export const requestReorderHarnesses = (
	roomId: string,
	harnessIds: string[],
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([reorderHarnessesCommand(roomId, harnessIds)], deps);
