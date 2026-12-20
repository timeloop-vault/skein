// Harness lookups for Live Context rows (#1030). A room-token call with no
// X-Skein-Harness header (e.g. send_message) stores an empty harnessId, and
// `harnessKey` throws on an empty id on purpose, so the lookups guard it here
// instead of loosening the key builder.

import { type DaemonId, type HarnessKey, harnessKey } from "../daemonKeys.ts";
import { type HarnessKindOf, isHarnessKind, resolveHarnessKind } from "../harnessAttribution.ts";
import type { HarnessKind } from "../types.ts";

/** Shown for a row whose harness is unknown (empty id). */
export const UNKNOWN_HARNESS_NAME = "unknown harness";

/** Stored kind, else the current harness's, else null (unknown chip, #538). */
export function makeHarnessKindOf(
	daemon: DaemonId,
	harnesses: readonly { key: HarnessKey; kind: HarnessKind }[],
): HarnessKindOf {
	const byKey = new Map<HarnessKey, HarnessKind>(harnesses.map((h) => [h.key, h.kind]));
	return (harnessId, storedKind) => {
		if (harnessId === "") return isHarnessKind(storedKind) ? storedKind : null;
		return resolveHarnessKind(storedKind, harnessKey(daemon, harnessId), byKey);
	};
}

/** Current harness name, else the id (closed since logged), else a fallback. */
export function makeHarnessNameOf(
	daemon: DaemonId,
	harnesses: readonly { key: HarnessKey; name: string }[],
): (harnessId: string) => string {
	const byKey = new Map<HarnessKey, string>(harnesses.map((h) => [h.key, h.name]));
	return (harnessId) => {
		if (harnessId === "") return UNKNOWN_HARNESS_NAME;
		return byKey.get(harnessKey(daemon, harnessId)) ?? harnessId;
	};
}
