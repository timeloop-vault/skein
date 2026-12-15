import { describe, expect, it } from "vitest";
import { reorderedRooms } from "./roomReorder.ts";
import type { Room } from "./types.ts";

function room(id: string, opts: Partial<Room> = {}): Room {
	return {
		id,
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...opts,
	};
}

const none: ReadonlySet<string> = new Set();
const ids = (rooms: Room[]) => rooms.map((r) => r.id);

describe("reorderedRooms", () => {
	it("moves a plain room before another plain room", () => {
		const rooms = [room("a"), room("b"), room("c")];
		expect(ids(reorderedRooms(rooms, "c", "a", "before", none))).toEqual(["c", "a", "b"]);
		expect(ids(reorderedRooms(rooms, "a", "c", "after", none))).toEqual(["b", "c", "a"]);
	});

	it("moves a whole group as one segment", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const p = room("p");
		expect(ids(reorderedRooms([main, wt, p], "p", "main", "before", none))).toEqual([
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
		expect(ids(reorderedRooms([main, w1, w2, p], "w2", "w1", "before", none))).toEqual([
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
		expect(reorderedRooms(rooms, "p", "p", "before", none)).toBe(rooms);
		// A member dropped outside its group is refused.
		expect(reorderedRooms(rooms, "w1", "p", "after", none)).toBe(rooms);
	});
});
