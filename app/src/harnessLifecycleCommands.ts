// #758 batch 3: builders and requests for the harness lifecycle intents
// (crates/skein-proto/src/room_commands.rs). Pure builders, plus `request*`
// helpers that send one batch through `executeRoomCommands`.

import {
	type CommandDeps,
	defaultCommandDeps,
	executeRoomCommands,
	type RoomCommand,
} from "./roomCommands.ts";
import type { Harness } from "./types.ts";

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
