import { ArgvPrepareError, reportArgvFailure, reportRoomCommandFailure } from "./argvFailure.ts";
import type { RoomKey } from "./daemonKeys.ts";
import type { Room } from "./types.ts";

// Split out of `useHarnessCreation.ts` (#990, size limit): the toast for a
// rejected user-driven creation. Agent callers use the throwing versions and
// answer their request with the error instead.
export const reportUserCreationFailure = (
	rooms: readonly Room[],
	roomKey: RoomKey | "",
	action: string,
	err: unknown,
) => {
	const owner = rooms.find((r) => r.key === roomKey);
	if (!(err instanceof ArgvPrepareError)) {
		console.warn("[skein] add harness refused:", err);
		reportRoomCommandFailure(action, err, owner);
		return;
	}
	reportArgvFailure(action, err, owner);
};
