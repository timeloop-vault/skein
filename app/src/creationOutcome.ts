// What a user-driven creation tells its caller (#730). The New Room dialog
// sets a busy flag before it commits and has to know whether the room was
// made: on a refused daemon argv call nothing exists, so the dialog must
// come back usable with the user's input intact rather than say "Creating…"
// forever.

import { ArgvPrepareError } from "./argvFailure.ts";
import type { RoomKey } from "./daemonKeys.ts";

/** The ids a pending room fixes for all of its create attempts (#449). */
export interface RoomIds {
	roomId: string;
	harnessId: string;
}

export interface CreateRoomOptions {
	/** #449: the dialog is long gone and focus is the caller's to decide. */
	background?: boolean;
	ids?: RoomIds;
	/** #449: an earlier create with these ids may have made the room. */
	retry?: boolean;
}

export type CreationOutcome =
	/** `roomKey` is the room made, for a caller that selects it later (#449). */
	{ ok: true; roomKey?: RoomKey } | { ok: false; error: string };

/** `runUserCreation` for a room, answering which room was made (#449). */
export async function runRoomCreation(
	create: () => Promise<{ roomKey: RoomKey }>,
	report: (err: ArgvPrepareError) => void,
): Promise<CreationOutcome> {
	let roomKey: RoomKey | undefined;
	const outcome = await runUserCreation(async () => {
		roomKey = (await create()).roomKey;
	}, report);
	return outcome.ok && roomKey ? { ok: true, roomKey } : outcome;
}

/** Run a creation for a user entry point. A rejected daemon argv call is
 *  reported (toast, via `report`) and answered with `{ ok: false }`; anything
 *  else is a bug and still throws. Agent callers do not come through here:
 *  they call the throwing creation directly and answer their request with it. */
export async function runUserCreation(
	create: () => Promise<unknown>,
	report: (err: ArgvPrepareError) => void,
): Promise<CreationOutcome> {
	try {
		await create();
		return { ok: true };
	} catch (err) {
		if (!(err instanceof ArgvPrepareError)) throw err;
		report(err);
		return { ok: false, error: err.message };
	}
}
