// #758 batch 2: `patchRoom` with the revision guard. The daemon refuses a
// `patchRoom` whose `expectedRevision` is stale. The client's own copy of
// `Room.revision` can lag the daemon (it only follows rooms-changed events), so a first attempt can be stale for no real
// change: on `stale_revision` read the daemon's revision and retry.

import { invoke } from "@tauri-apps/api/core";
import {
	type DaemonId,
	type HarnessKey,
	type RoomKey,
	splitHarnessKey,
	splitRoomKey,
} from "./daemonKeys.ts";
import {
	executeRoomCommandsOutcome,
	type RoomCommand,
	type RoomsExecuteOutcome,
} from "./roomCommands.ts";
import type { WireRoom } from "./types.ts";

export const MAX_PATCH_ATTEMPTS = 3;

export interface PatchDeps {
	/** The revision of the client's own copy of the room. */
	localRevision: (room: RoomKey) => number | undefined;
	/** The room's daemon's revision (absent = 0); undefined when the room is gone. */
	freshRevision: (room: RoomKey) => Promise<number | undefined>;
	execute: (daemon: DaemonId, commands: RoomCommand[]) => Promise<RoomsExecuteOutcome>;
}

/** Reads `rooms_list` of the room's daemon (a JSON array of every room it
 *  stores, wire ids: matched by bare id within that daemon only). */
async function listedRevision(key: RoomKey): Promise<number | undefined> {
	const { daemon, roomId } = splitRoomKey(key);
	const rooms = await invoke<Pick<WireRoom, "id" | "revision">[]>("rooms_list", { daemon });
	const room = rooms.find((r) => r.id === roomId);
	return room ? (room.revision ?? 0) : undefined;
}

export const defaultPatchDeps: Omit<PatchDeps, "localRevision"> = {
	freshRevision: listedRevision,
	execute: (daemon, commands) => executeRoomCommandsOutcome(daemon, commands),
};

/** Patches `fields` of a room (a JSON null value removes the key). Empty
 *  `fields` send nothing. Throws on any refusal other than a recoverable
 *  `stale_revision`; resolves quietly when the room is gone. */
export const patchRoom = (
	room: RoomKey,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
): Promise<void> =>
	patchWithRetry("patchRoom", room, fields, given, (expectedRevision) => ({
		type: "patchRoom",
		roomId: splitRoomKey(room).roomId,
		expectedRevision,
		fields,
	}));

/** Same contract as `patchRoom`, for one harness's fields. The revision
 *  guarded is the room's. */
export const patchHarness = (
	room: RoomKey,
	harness: HarnessKey,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
): Promise<void> =>
	patchWithRetry("patchHarness", room, fields, given, (expectedRevision) => ({
		type: "patchHarness",
		roomId: splitRoomKey(room).roomId,
		harnessId: splitHarnessKey(harness).harnessId,
		expectedRevision,
		fields,
	}));

async function patchWithRetry(
	label: string,
	room: RoomKey,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
	build: (expectedRevision: number) => RoomCommand,
): Promise<void> {
	if (Object.keys(fields).length === 0) return;
	const deps: PatchDeps = { ...defaultPatchDeps, ...given };
	let expectedRevision = deps.localRevision(room) ?? 0;
	for (let attempt = 1; ; attempt++) {
		const outcome = await deps.execute(splitRoomKey(room).daemon, [build(expectedRevision)]);
		const refusal = outcome.refused[0];
		if (!refusal) return;
		if (refusal.reason !== "stale_revision") {
			throw new Error(`the daemon refused ${label}: ${refusal.reason}`);
		}
		if (attempt >= MAX_PATCH_ATTEMPTS) {
			throw new Error(`the daemon refused ${label}: ${refusal.reason} (after ${attempt} attempts)`);
		}
		const fresh = await deps.freshRevision(room);
		if (fresh === undefined) return;
		expectedRevision = fresh;
	}
}
