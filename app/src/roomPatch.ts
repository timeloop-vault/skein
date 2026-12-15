// #758 batch 2: `patchRoom` with the revision guard. The daemon refuses a
// `patchRoom` whose `expectedRevision` is stale. The client's own copy of
// `Room.revision` lags after its own legacy `rooms_apply` (it only follows
// foreign rooms-changed events), so a first attempt can be stale for no real
// change: on `stale_revision` read the daemon's revision and retry.

import { invoke } from "@tauri-apps/api/core";
import {
	executeRoomCommandsOutcome,
	type RoomCommand,
	type RoomsExecuteOutcome,
} from "./roomCommands.ts";
import type { Room } from "./types.ts";

export const MAX_PATCH_ATTEMPTS = 3;

export interface PatchDeps {
	/** The revision of the client's own copy of the room. */
	localRevision: (roomId: string) => number | undefined;
	/** The daemon's revision (absent = 0); undefined when the room is gone. */
	freshRevision: (roomId: string) => Promise<number | undefined>;
	execute: (commands: RoomCommand[]) => Promise<RoomsExecuteOutcome>;
}

/** Reads `rooms_list` (a JSON array of every stored room). */
async function listedRevision(roomId: string): Promise<number | undefined> {
	const rooms = await invoke<Pick<Room, "id" | "revision">[]>("rooms_list");
	const room = rooms.find((r) => r.id === roomId);
	return room ? (room.revision ?? 0) : undefined;
}

export const defaultPatchDeps: Omit<PatchDeps, "localRevision"> = {
	freshRevision: listedRevision,
	execute: (commands) => executeRoomCommandsOutcome(commands),
};

/** Patches `fields` of a room (a JSON null value removes the key). Empty
 *  `fields` send nothing. Throws on any refusal other than a recoverable
 *  `stale_revision`; resolves quietly when the room is gone. */
export const patchRoom = (
	roomId: string,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
): Promise<void> =>
	patchWithRetry("patchRoom", roomId, fields, given, (expectedRevision) => ({
		type: "patchRoom",
		roomId,
		expectedRevision,
		fields,
	}));

/** Same contract as `patchRoom`, for one harness's fields. The revision
 *  guarded is the room's. */
export const patchHarness = (
	roomId: string,
	harnessId: string,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
): Promise<void> =>
	patchWithRetry("patchHarness", roomId, fields, given, (expectedRevision) => ({
		type: "patchHarness",
		roomId,
		harnessId,
		expectedRevision,
		fields,
	}));

async function patchWithRetry(
	label: string,
	roomId: string,
	fields: Record<string, unknown>,
	given: Pick<PatchDeps, "localRevision"> & Partial<PatchDeps>,
	build: (expectedRevision: number) => RoomCommand,
): Promise<void> {
	if (Object.keys(fields).length === 0) return;
	const deps: PatchDeps = { ...defaultPatchDeps, ...given };
	let expectedRevision = deps.localRevision(roomId) ?? 0;
	for (let attempt = 1; ; attempt++) {
		const outcome = await deps.execute([build(expectedRevision)]);
		const refusal = outcome.refused[0];
		if (!refusal) return;
		if (refusal.reason !== "stale_revision") {
			throw new Error(`the daemon refused ${label}: ${refusal.reason}`);
		}
		if (attempt >= MAX_PATCH_ATTEMPTS) {
			throw new Error(`the daemon refused ${label}: ${refusal.reason} (after ${attempt} attempts)`);
		}
		const fresh = await deps.freshRevision(roomId);
		if (fresh === undefined) return;
		expectedRevision = fresh;
	}
}
