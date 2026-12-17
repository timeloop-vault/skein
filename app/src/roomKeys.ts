// Converters between the wire room (what the daemon sends and what commands
// send it) and the client room, which carries a daemon-qualified key (#986).
// A key must never reach the daemon, so everything that builds a record for a
// command goes through the wire types.
//
// Pure: no React, no Tauri.

import { type DaemonId, type HarnessKey, harnessKey, type RoomKey, roomKey } from "./daemonKeys.ts";
import type { Harness, Room, WireHarness, WireRoom } from "./types.ts";

export function toClientHarness(daemon: DaemonId, wire: WireHarness): Harness {
	return { ...wire, key: harnessKey(daemon, wire.id) };
}

export function toClientRoom(daemon: DaemonId, wire: WireRoom): Room {
	return {
		...wire,
		key: roomKey(daemon, wire.id),
		daemon,
		harnesses: wire.harnesses.map((h) => toClientHarness(daemon, h)),
	};
}

export function toWireHarness(harness: Harness): WireHarness {
	const { key: _key, ...wire } = harness;
	return wire;
}

export function toWireRoom(room: Room): WireRoom {
	const { key: _key, daemon: _daemon, harnesses, ...rest } = room;
	return { ...rest, harnesses: harnesses.map(toWireHarness) };
}

/** The room's active harness as a key, or null when it has none: a room with no
 *  harnesses keeps `activeHarnessId === ""`, and `harnessKey` throws on that. */
export function activeHarnessKeyOf(room: {
	daemon: DaemonId;
	activeHarnessId: string;
}): HarnessKey | null {
	return room.activeHarnessId === "" ? null : harnessKey(room.daemon, room.activeHarnessId);
}

/** The active room: a key, or "" before any room is chosen (boot, none left). */
export type ActiveRoomKey = RoomKey | "";
