// #758 batch 2: builders and requests for the room lifecycle intents
// (crates/skein-proto/src/room_commands.rs). Pure builders, plus `request*`
// helpers that send one batch through `executeRoomCommands`.

import {
	type CommandDeps,
	defaultCommandDeps,
	executeRoomCommands,
	type RoomCommand,
	restartCommandsFor,
} from "./roomCommands.ts";
import type { RepoIdentity, Room } from "./types.ts";

export const createRoomCommand = (room: Room): RoomCommand => ({ type: "createRoom", room });

export const renameRoomCommand = (roomId: string, name: string): RoomCommand => ({
	type: "renameRoom",
	roomId,
	name,
});

export const archiveRoomCommand = (roomId: string): RoomCommand => ({
	type: "archiveRoom",
	roomId,
});

export const unarchiveRoomCommand = (roomId: string): RoomCommand => ({
	type: "unarchiveRoom",
	roomId,
});

export const reorderRoomsCommand = (roomIds: string[]): RoomCommand => ({
	type: "reorderRooms",
	roomIds,
});

export const deleteRoomCommand = (roomId: string): RoomCommand => ({
	type: "deleteRoom",
	roomId,
});

export const setRoomRetiredCommand = (roomId: string, retired: boolean): RoomCommand => ({
	type: "setRoomRetired",
	roomId,
	retired,
});

export interface RepointTarget {
	cwd: string;
	/** Absent clears the stored `repoRoot` in the daemon. */
	repoRoot?: string;
	/** Absent keeps the stored identity. */
	repoIdentity?: RepoIdentity;
}

/** The `repointRoom` command, then (when `restart`) a restart of each PTY
 *  harness of `room`. Optional keys are absent from the JSON when undefined. */
export function repointCommands(
	room: Room,
	target: RepointTarget,
	restart: boolean,
): RoomCommand[] {
	const repoint: RoomCommand = {
		type: "repointRoom",
		roomId: room.id,
		cwd: target.cwd,
		...(target.repoRoot === undefined ? {} : { repoRoot: target.repoRoot }),
		...(target.repoIdentity === undefined ? {} : { repoIdentity: target.repoIdentity }),
	};
	return restart ? [repoint, ...restartCommandsFor(room)] : [repoint];
}

export const requestCreateRoom = (room: Room, deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands([createRoomCommand(room)], deps);

export const requestCreateRooms = (rooms: Room[], deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands(rooms.map(createRoomCommand), deps);

export const requestRenameRoom = (
	roomId: string,
	name: string,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([renameRoomCommand(roomId, name)], deps);

export const requestArchiveRoom = (roomId: string, deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands([archiveRoomCommand(roomId)], deps);

/** One batch: archive, then mark retired. */
export const requestArchiveAndRetireRoom = (
	roomId: string,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands([archiveRoomCommand(roomId), setRoomRetiredCommand(roomId, true)], deps);

export const requestUnarchiveRoom = (roomId: string, deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands([unarchiveRoomCommand(roomId)], deps);

export const requestReorderRooms = (roomIds: string[], deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands([reorderRoomsCommand(roomIds)], deps);

export const requestDeleteRooms = (roomIds: string[], deps: CommandDeps = defaultCommandDeps) =>
	executeRoomCommands(roomIds.map(deleteRoomCommand), deps);

export const requestSetRoomsRetired = (
	roomIds: string[],
	retired: boolean,
	deps: CommandDeps = defaultCommandDeps,
) =>
	executeRoomCommands(
		roomIds.map((id) => setRoomRetiredCommand(id, retired)),
		deps,
	);
