import { describe, expect, it } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import type { Room } from "../types.ts";
import {
	cacheEntries,
	loadRoomList,
	type RoomListStorage,
	removeRoomList,
	saveRoomList,
	stubRooms,
} from "./roomListCache.ts";

const daemon = asDaemonId("dm1");
const KEY = "skein:hostRooms:dm1";

function memory(): RoomListStorage & { map: Map<string, string> } {
	const map = new Map<string, string>();
	return {
		map,
		getItem: (k) => map.get(k) ?? null,
		setItem: (k, v) => void map.set(k, v),
		removeItem: (k) => void map.delete(k),
	};
}

const room = (id: string, over: Partial<Room> = {}): Room =>
	({
		id,
		key: `dm1/${id}`,
		daemon,
		name: `room ${id}`,
		task: "secret task",
		status: "running",
		badge: 3,
		harnesses: [{ id: "h" }],
		activeHarnessId: "h",
		cwd: "/home/u/proj",
		branch: "b",
		...over,
	}) as unknown as Room;

describe("roomListCache", () => {
	it("round trips names, ids and repoRoot in order, leaving archived out", () => {
		const s = memory();
		saveRoomList(s, daemon, [room("b", { repoRoot: "/r" }), room("a", { archived: 5 }), room("c")]);
		expect(loadRoomList(s, daemon)).toEqual([
			{ id: "b", name: "room b", repoRoot: "/r" },
			{ id: "c", name: "room c" },
		]);
	});
	it("stores nothing but the three fields", () => {
		expect(cacheEntries([room("a", { repoRoot: "/r" })])).toEqual([
			{ id: "a", name: "room a", repoRoot: "/r" },
		]);
		const s = memory();
		saveRoomList(s, daemon, [room("a")]);
		expect(s.map.get(KEY)).not.toMatch(/harnesses|cwd|secret|status/);
	});
	it("corrupt or missing JSON is an empty list", () => {
		const s = memory();
		expect(loadRoomList(s, daemon)).toEqual([]);
		s.map.set(KEY, "{nope");
		expect(loadRoomList(s, daemon)).toEqual([]);
		s.map.set(KEY, '{"a":1}');
		expect(loadRoomList(s, daemon)).toEqual([]);
	});
	it("drops unknown fields and malformed entries on load", () => {
		const s = memory();
		s.map.set(
			KEY,
			JSON.stringify([
				{ id: "a", name: "A", signoff: { approved: true }, harnesses: [1], cwd: "/x" },
				{ id: 5, name: "bad" },
				null,
				{ id: "", name: "empty id" },
			]),
		);
		expect(loadRoomList(s, daemon)).toEqual([{ id: "a", name: "A" }]);
	});
	it("remove clears the entry", () => {
		const s = memory();
		saveRoomList(s, daemon, [room("a")]);
		removeRoomList(s, daemon);
		expect(loadRoomList(s, daemon)).toEqual([]);
	});
	it("stubs are inert: keyed, no harnesses, no cwd, no branch", () => {
		const [stub] = stubRooms(daemon, [{ id: "a", name: "A", repoRoot: "/r" }]);
		expect(stub?.key).toBe("dm1/a");
		expect(stub?.daemon).toBe(daemon);
		expect(stub?.harnesses).toEqual([]);
		expect(stub?.activeHarnessId).toBe("");
		expect(stub?.cwd).toBeUndefined();
		expect(stub?.branch).toBeUndefined();
		expect(stub?.repoRoot).toBe("/r");
	});
});
