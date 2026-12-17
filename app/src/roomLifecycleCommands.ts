// #758 batch 2: builders and requests for the room lifecycle intents
// (crates/skein-proto/src/room_commands.rs). Pure builders, plus `request*`
// helpers that send one batch through `executeRoomCommands`.

import { type DaemonId, type RoomKey, splitRoomKey } from "./daemonKeys.ts";
import {
	type CommandDeps,
	defaultCommandDeps,
	executeForRooms,
	executeRoomCommands,
	type RoomCommand,
	restartCommandsFor,
} from "./roomCommands.ts";
import type { RepoIdentity, Room, WireRoom } from "./types.ts";

export const createRoomCommand = (room: WireRoom): RoomCommand => ({ type: "createRoom", room });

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

/** Room commands name the daemon of the room they act on (#986). */
export const requestCreateRoom = (
	daemon: DaemonId,
	room: WireRoom,
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands(daemon, [createRoomCommand(room)], deps);

export const requestCreateRooms = (
	daemon: DaemonId,
	rooms: WireRoom[],
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands(daemon, rooms.map(createRoomCommand), deps);

export const requestRenameRoom = (
	room: RoomKey,
	name: string,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(daemon, [renameRoomCommand(roomId, name)], deps);
};

export const requestArchiveRoom = (room: RoomKey, deps: CommandDeps = defaultCommandDeps) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(daemon, [archiveRoomCommand(roomId)], deps);
};

/** One batch: archive, then mark retired. */
export const requestArchiveAndRetireRoom = (
	room: RoomKey,
	deps: CommandDeps = defaultCommandDeps,
) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[archiveRoomCommand(roomId), setRoomRetiredCommand(roomId, true)],
		deps,
	);
};

export const requestUnarchiveRoom = (room: RoomKey, deps: CommandDeps = defaultCommandDeps) => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(daemon, [unarchiveRoomCommand(roomId)], deps);
};

/** `roomIds` are the bare ids of ONE daemon's rooms: the order is per daemon. */
export const requestReorderRooms = (
	daemon: DaemonId,
	roomIds: string[],
	deps: CommandDeps = defaultCommandDeps,
) => executeRoomCommands(daemon, [reorderRoomsCommand(roomIds)], deps);

/** One call per daemon the keys belong to. */
export const requestDeleteRooms = (rooms: RoomKey[], deps: CommandDeps = defaultCommandDeps) =>
	executeForRooms(rooms, (ids) => ids.map(deleteRoomCommand), deps);

export const requestSetRoomsRetired = (
	rooms: RoomKey[],
	retired: boolean,
	deps: CommandDeps = defaultCommandDeps,
) => executeForRooms(rooms, (ids) => ids.map((id) => setRoomRetiredCommand(id, retired)), deps);
