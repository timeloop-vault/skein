// The harnesses that report a context size (#368), as `{key, agent}` refs, for
// the room and group tab marks (#845: the agent picks the limit). Callers
// memoize on a JSON key of the result.

import { CONTEXT_SIZE_KINDS } from "./contextSize.ts";
import type { Room } from "./types.ts";
import type { ContextHarnessRef } from "./useContextThreshold.ts";

export function contextHarnessRefs(rooms: readonly Pick<Room, "harnesses">[]): ContextHarnessRef[] {
	return rooms.flatMap((r) =>
		r.harnesses
			.filter((h) => CONTEXT_SIZE_KINDS.has(h.kind))
			.map((h) => ({ key: h.key, agent: h.agent })),
	);
}
