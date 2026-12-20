// The room-list cache of a remote host (#989, D6): just enough to draw dimmed
// tabs while the host is unreachable. Deliberately names, ids and the repo
// group only: no harnesses, status, sign-off or paths, so nothing stale or
// sensitive is kept at rest and nothing can be acted on from a stub.
// Pure over an injected storage: no React, no Tauri.

import { type DaemonId, roomKey } from "../daemonKeys.ts";
import type { Room } from "../types.ts";

export interface CachedRoom {
	id: string;
	name: string;
	repoRoot?: string;
}

export interface RoomListStorage {
	getItem(key: string): string | null;
	setItem(key: string, value: string): void;
	removeItem(key: string): void;
}

const storageKey = (daemon: DaemonId): string => `skein:hostRooms:${daemon}`;

export function cacheEntries(rooms: Room[]): CachedRoom[] {
	const out: CachedRoom[] = [];
	for (const r of rooms) {
		if (r.archived !== undefined) continue;
		out.push(
			r.repoRoot === undefined
				? { id: r.id, name: r.name }
				: { id: r.id, name: r.name, repoRoot: r.repoRoot },
		);
	}
	return out;
}

/** Tolerant: anything unreadable is an empty list, and only the three known
 *  fields survive, so a hand-edited or future entry cannot carry more. */
export function loadRoomList(storage: RoomListStorage, daemon: DaemonId): CachedRoom[] {
	try {
		const parsed: unknown = JSON.parse(storage.getItem(storageKey(daemon)) ?? "null");
		if (!Array.isArray(parsed)) return [];
		const out: CachedRoom[] = [];
		for (const e of parsed as unknown[]) {
			if (typeof e !== "object" || e === null) continue;
			const o = e as Record<string, unknown>;
			if (typeof o.id !== "string" || o.id === "" || typeof o.name !== "string") continue;
			out.push(
				typeof o.repoRoot === "string"
					? { id: o.id, name: o.name, repoRoot: o.repoRoot }
					: { id: o.id, name: o.name },
			);
		}
		return out;
	} catch {
		return [];
	}
}

export function saveRoomList(storage: RoomListStorage, daemon: DaemonId, rooms: Room[]): void {
	try {
		storage.setItem(storageKey(daemon), JSON.stringify(cacheEntries(rooms)));
	} catch {
		// Best effort: a full or blocked store just means no dimmed tabs.
	}
}

export function removeRoomList(storage: RoomListStorage, daemon: DaemonId): void {
	try {
		storage.removeItem(storageKey(daemon));
	} catch {
		// Best effort.
	}
}

/** Client rooms for the strip. No harnesses, cwd or branch, and the same key
 *  helper as `toClientRoom`, so a stub is addressable but inert. */
export function stubRooms(daemon: DaemonId, cached: CachedRoom[]): Room[] {
	return cached.map((c) => ({
		id: c.id,
		key: roomKey(daemon, c.id),
		daemon,
		name: c.name,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...(c.repoRoot === undefined ? {} : { repoRoot: c.repoRoot }),
	}));
}
