import { describe, expect, it } from "vitest";
import { asDaemonId, type RoomKey, roomKey } from "./daemonKeys.ts";
import { daemonRoomOrder, reorderedRooms } from "./roomReorder.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

function room(id: string, opts: Partial<Room> = {}): Room {
	return {
		id,
		...roomKeys(id),
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...opts,
	};
}

const none: ReadonlySet<RoomKey> = new Set();
const K = (id: string): RoomKey => roomKey(TEST_DAEMON, id);
const ids = (rooms: Room[]) => rooms.map((r) => r.id);

describe("reorderedRooms", () => {
	it("moves a plain room before another plain room", () => {
		const rooms = [room("a"), room("b"), room("c")];
		expect(ids(reorderedRooms(rooms, K("c"), K("a"), "before", none))).toEqual(["c", "a", "b"]);
		expect(ids(reorderedRooms(rooms, K("a"), K("c"), "after", none))).toEqual(["b", "c", "a"]);
	});

	it("moves a whole group as one segment", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const p = room("p");
		expect(ids(reorderedRooms([main, wt, p], K("p"), K("main"), "before", none))).toEqual([
			"p",
			"main",
			"wt",
		]);
	});

	it("reorders a group member within its group", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const w1 = room("w1", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const w2 = room("w2", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const p = room("p");
		expect(ids(reorderedRooms([main, w1, w2, p], K("w2"), K("w1"), "before", none))).toEqual([
			"main",
			"w2",
			"w1",
			"p",
		]);
	});

	it("returns the same array for a no-op", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const w1 = room("w1", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const rooms = [main, w1, room("p")];
		expect(reorderedRooms(rooms, K("p"), K("p"), "before", none)).toBe(rooms);
		// A member dropped outside its group is refused.
		expect(reorderedRooms(rooms, K("w1"), K("p"), "after", none)).toBe(rooms);
	});
});

describe("reorderedRooms across daemons (#986)", () => {
	const dB = asDaemonId("d-b");
	const kb = (id: string): RoomKey => roomKey(dB, id);
	const onB = (id: string, opts: Partial<Room> = {}) => room(id, { ...roomKeys(id, dB), ...opts });

	it("refuses a drop of a room onto a room of another daemon", () => {
		const rooms = [room("a"), onB("a"), room("b")];
		expect(reorderedRooms(rooms, K("a"), kb("a"), "after", none)).toBe(rooms);
		expect(reorderedRooms(rooms, kb("a"), K("b"), "before", none)).toBe(rooms);
	});

	it("refuses a group drag onto a room of another daemon", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const other = onB("x");
		const rooms = [main, wt, other];
		const seg = `g:${TEST_DAEMON}//repo`;
		expect(reorderedRooms(rooms, seg, kb("x"), "after", none)).toBe(rooms);
	});

	it("keeps same-id rooms of two daemons apart when reordering one", () => {
		const rooms = [room("a"), onB("a"), room("b"), onB("b")];
		const out = reorderedRooms(rooms, K("b"), K("a"), "before", none);
		expect(out.filter((r) => r.daemon === TEST_DAEMON).map((r) => r.id)).toEqual(["b", "a"]);
		expect(out.filter((r) => r.daemon === dB).map((r) => r.id)).toEqual(["a", "b"]);
	});
});

describe("daemonRoomOrder", () => {
	const dB = asDaemonId("d-b");
	const kb = (id: string): RoomKey => roomKey(dB, id);
	const onB = (id: string) => room(id, roomKeys(id, dB));

	it("yields the dragged room's daemon and only its bare ids", () => {
		const rooms = [room("a"), onB("a"), room("b"), onB("c")];
		expect(daemonRoomOrder(rooms, K("b"), K("a"), "before", none)).toEqual({
			daemon: TEST_DAEMON,
			roomIds: ["b", "a"],
		});
		expect(daemonRoomOrder(rooms, kb("c"), kb("a"), "before", none)).toEqual({
			daemon: dB,
			roomIds: ["c", "a"],
		});
	});

	it("is null for a refused cross-daemon drop and for a no-op", () => {
		const rooms = [room("a"), onB("a"), room("b")];
		expect(daemonRoomOrder(rooms, K("a"), kb("a"), "after", none)).toBeNull();
		expect(daemonRoomOrder(rooms, K("a"), K("a"), "after", none)).toBeNull();
	});
});
