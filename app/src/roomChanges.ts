// Applies daemon room changes (#729) to the local rooms state. Idempotent, and
// keeps object identity for anything that did not change. Since #986 the state
// holds the rooms of several daemons and a change touches only the rooms of
// the daemon that sent it.

import type { DaemonId } from "./daemonKeys.ts";
import { toClientRoom } from "./roomKeys.ts";
import { deepEqual, type RoomChange } from "./roomsWire.ts";
import type { Harness, Room } from "./types.ts";

function mergeHarnesses(local: readonly Harness[], remote: readonly Harness[]): Harness[] {
	const localById = new Map(local.map((h) => [h.id, h]));
	const merged = remote.map((h) => {
		const old = localById.get(h.id);
		if (old === undefined) return h;
		// Replace: the remote harness is the truth.
		return deepEqual(old, h) ? old : h;
	});
	const same = merged.length === local.length && merged.every((h, i) => h === local[i]);
	return same ? (local as Harness[]) : merged;
}

function mergeRoom(local: Room, remote: Room): Room {
	// Replace: absent keys in the remote mean absent.
	const merged: Room = {
		...remote,
		harnesses: mergeHarnesses(local.harnesses, remote.harnesses),
	};
	return deepEqual(merged, local) ? local : merged;
}

/**
 * Reorders `daemon`'s rooms among the slots they already occupy: listed ids
 * first, in the listed order, then the unlisted ones in their old order.
 * Other daemons' rooms never move.
 */
function reorder(
	rooms: readonly Room[],
	daemon: DaemonId,
	ids: readonly string[],
): readonly Room[] {
	const mine = rooms.filter((r) => r.daemon === daemon);
	const byId = new Map(mine.map((r) => [r.id, r]));
	const listed = new Set<string>();
	const ordered: Room[] = [];
	for (const id of ids) {
		const r = byId.get(id);
		if (r !== undefined && !listed.has(id)) {
			listed.add(id);
			ordered.push(r);
		}
	}
	for (const r of mine) {
		if (!listed.has(r.id)) ordered.push(r);
	}
	if (ordered.every((r, i) => r === mine[i])) return rooms;
	let next = 0;
	return rooms.map((r) => (r.daemon === daemon ? (ordered[next++] ?? r) : r));
}

export function applyRoomChanges(
	rooms: readonly Room[],
	daemon: DaemonId,
	changes: readonly RoomChange[],
): Room[] {
	let cur: readonly Room[] = rooms;
	const isMine = (r: Room, id: string): boolean => r.daemon === daemon && r.id === id;
	for (const c of changes) {
		switch (c.type) {
			case "roomPut": {
				const room = toClientRoom(daemon, c.room);
				const i = cur.findIndex((r) => isMine(r, room.id));
				if (i < 0) {
					cur = [...cur, room];
					break;
				}
				const local = cur[i];
				if (local === undefined) break;
				const merged = mergeRoom(local, room);
				if (merged !== local) cur = cur.map((r, j) => (j === i ? merged : r));
				break;
			}
			case "roomRemoved":
				if (cur.some((r) => isMine(r, c.roomId))) cur = cur.filter((r) => !isMine(r, c.roomId));
				break;
			case "roomsOrder":
				cur = reorder(cur, daemon, c.roomIds);
				break;
		}
	}
	return cur === rooms ? (rooms as Room[]) : [...cur];
}
