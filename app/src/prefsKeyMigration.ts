// One-time migration of prefs that held a bare room or harness id (#986).
// Since #986 five persisted items hold daemon-qualified keys
// (`<daemonId>/<id>`); before it they held bare ids, which all belong to the
// local daemon. This rewrites each bare id to `<localDaemon>/<id>`.
//
// No "done" marker: every entry is decided on its own. An entry that already
// parses as a key is left alone (whichever daemon it names); a bare one is
// rewritten; when both a bare entry and its keyed form exist the keyed one
// wins and the bare one is removed. Running it again changes nothing, so a
// boot where the local id was not known yet is caught up at the next boot.
//
// Pure apart from the Storage it is handed; no React, no Tauri.

import { type DaemonId, harnessKey, roomKey } from "./daemonKeys.ts";

const PREFIX = "skein:";
export const LAST_ACTIVE_ROOM_ITEM = `${PREFIX}lastActiveRoom`;
export const DESIGN_PICKS_ITEM = `${PREFIX}designPicks`;
export const RIGHT_PANE_TABS_ITEM = `${PREFIX}rightPaneTabs`;
export const DOCKED_DESIGN_ITEM = `${PREFIX}dockedDesign`;
export const LAYOUT_PREFIX = `${PREFIX}liveContext:layout:`;

type KeyOf = (daemon: DaemonId, id: string) => string;

/** A bare id: non-empty and holding no "/" (a key always holds one). */
const isBare = (raw: string): boolean => raw !== "" && !raw.includes("/");

/** Parse an item as a plain JSON object, or null when it is absent or not one. */
function readObject(storage: Storage, item: string): Record<string, unknown> | null {
	const raw = storage.getItem(item);
	if (raw === null) return null;
	let parsed: unknown;
	try {
		parsed = JSON.parse(raw);
	} catch {
		return null;
	}
	if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
	return parsed as Record<string, unknown>;
}

/** Rewrite the bare keys of a map item and, when `valueKey` is given, its bare
 *  string values. Returns how many entries changed. */
function migrateMap(
	storage: Storage,
	item: string,
	daemon: DaemonId,
	entryKey: KeyOf,
	valueKey: KeyOf | null,
): number {
	const map = readObject(storage, item);
	if (map === null) return 0;
	const out: Record<string, unknown> = {};
	let changed = 0;
	const value = (v: unknown): unknown => {
		if (valueKey !== null && typeof v === "string" && isBare(v)) {
			changed++;
			return valueKey(daemon, v);
		}
		return v;
	};
	// Keyed entries first, so that a bare entry never overwrites its keyed form.
	for (const [k, v] of Object.entries(map)) {
		if (!isBare(k)) out[k] = value(v);
	}
	for (const [k, v] of Object.entries(map)) {
		if (!isBare(k)) continue;
		changed++;
		const nk = entryKey(daemon, k);
		if (!(nk in out)) out[nk] = value(v); // else the keyed one wins
	}
	if (changed > 0) storage.setItem(item, JSON.stringify(out));
	return changed;
}

function migrateLastActiveRoom(storage: Storage, daemon: DaemonId): number {
	const raw = storage.getItem(LAST_ACTIVE_ROOM_ITEM);
	if (raw === null || !isBare(raw)) return 0;
	storage.setItem(LAST_ACTIVE_ROOM_ITEM, roomKey(daemon, raw));
	return 1;
}

function migrateLayouts(storage: Storage, daemon: DaemonId): number {
	const found: string[] = [];
	for (let i = 0; i < storage.length; i++) {
		const k = storage.key(i);
		if (k?.startsWith(LAYOUT_PREFIX)) found.push(k);
	}
	let changed = 0;
	for (const k of found) {
		const id = k.slice(LAYOUT_PREFIX.length);
		if (!isBare(id)) continue;
		const target = LAYOUT_PREFIX + roomKey(daemon, id);
		const value = storage.getItem(k);
		// The keyed layout wins when both exist.
		if (value !== null && storage.getItem(target) === null) storage.setItem(target, value);
		storage.removeItem(k);
		changed++;
	}
	return changed;
}

/** Rewrite every bare room and harness id the five pref items hold to a key of
 *  `local`. Returns how many entries it changed (0 on a repeat run). A
 *  malformed item is left as it is; nothing here throws. */
export function migratePrefKeys(storage: Storage, local: DaemonId): number {
	const steps: Array<() => number> = [
		() => migrateLastActiveRoom(storage, local),
		() => migrateMap(storage, DESIGN_PICKS_ITEM, local, roomKey, harnessKey),
		() => migrateMap(storage, RIGHT_PANE_TABS_ITEM, local, roomKey, null),
		() => migrateMap(storage, DOCKED_DESIGN_ITEM, local, harnessKey, null),
		() => migrateLayouts(storage, local),
	];
	let total = 0;
	for (const step of steps) {
		try {
			total += step();
		} catch (e) {
			// A full or blocked store: the rest is caught up at the next boot.
			console.warn("[skein] prefs key migration step failed", e);
		}
	}
	return total;
}

export interface BootMigrationDeps {
	storage: Storage;
	/** The local daemon's id; null or a rejection when it is not known yet. */
	resolveId: () => Promise<DaemonId | null>;
	warn?: (msg: string, err?: unknown) => void;
}

/** Page boot: run the migration with the local daemon's id. Never throws and
 *  never needs the id: without it the migration waits for the next boot. */
export async function migratePrefKeysAtBoot(deps: BootMigrationDeps): Promise<void> {
	const warn = deps.warn ?? ((m, e) => console.warn(m, e));
	try {
		const id = await deps.resolveId();
		if (id === null) return;
		migratePrefKeys(deps.storage, id);
	} catch (e) {
		warn("[skein] prefs key migration skipped", e);
	}
}
