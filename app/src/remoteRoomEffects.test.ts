import { describe, expect, it } from "vitest";
import { asDaemonId, type RoomKey, roomKey } from "./daemonKeys.ts";
import { hk } from "./phaseTestSupport.ts";
import { goneHarnessIds, repairedActiveRoomId } from "./remoteRoomEffects.ts";
import type { GroupKey } from "./roomGroups.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Harness, Room } from "./types.ts";

function room(id: string, hs: string[] = [], opts: Partial<Room> = {}): Room {
	return {
		id,
		...roomKeys(id),
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: hs.map((h) => ({ id: h, ...harnessKeys(h) }) as Harness),
		activeHarnessId: hs[0] ?? "",
		...opts,
	};
}

const R = (id: string) => roomKey(TEST_DAEMON, id);

describe("repairedActiveRoomId", () => {
	const none = new Map<GroupKey, RoomKey>();

	it("leaves an open active room alone", () => {
		expect(repairedActiveRoomId([room("a"), room("b")], R("a"), none, null)).toBeNull();
	});

	describe("with nothing selected (#1026)", () => {
		const open = [room("a"), room("b")];

		it("picks the remembered open room", () => {
			expect(repairedActiveRoomId(open, "", none, R("b"))).toBe(R("b"));
		});

		it("falls back to the first open room", () => {
			const rooms = [
				room("z", [], { archived: 1 }),
				room("a"),
				room("old", [], { archived: 2 }),
				room("gated", [], { gate: "missingFolder" }),
			];
			for (const remembered of [null, R("old"), R("gated"), R("unknown")]) {
				expect(repairedActiveRoomId(rooms, "", none, remembered)).toBe(R("a"));
			}
		});

		it("picks nothing without an open room", () => {
			expect(repairedActiveRoomId([], "", none, R("a"))).toBeNull();
			const archived = [room("a", [], { archived: 1 })];
			expect(repairedActiveRoomId(archived, "", none, R("a"))).toBeNull();
		});
	});

	it("keeps a selection when another daemon's rooms arrive, remembered one included", () => {
		const b = asDaemonId("d-b");
		const onB = { ...room("r"), ...roomKeys("r", b) } as Room;
		expect(repairedActiveRoomId([room("a"), onB], R("a"), none, onB.key)).toBeNull();
	});

	it("moves off a room that was archived remotely", () => {
		const rooms = [room("a", [], { archived: 5 }), room("b")];
		expect(repairedActiveRoomId(rooms, R("a"), none, null)).toBe(R("b"));
	});

	it("moves off a room that was removed", () => {
		expect(repairedActiveRoomId([room("b")], R("a"), none, null)).toBe(R("b"));
	});

	it("picks the neighbour the user's own close would pick", () => {
		const rooms = [room("a"), room("b", [], { archived: 5 }), room("c")];
		expect(repairedActiveRoomId(rooms, R("b"), none, null)).toBe(R("a"));
	});

	it("returns empty when no open room is left", () => {
		expect(repairedActiveRoomId([room("a", [], { archived: 1 })], R("a"), none, null)).toBe("");
	});
});

describe("goneHarnessIds with two daemons (#986)", () => {
	it("a same-named harness on another daemon does not hide one that went", () => {
		const b = asDaemonId("d-b");
		const onB = {
			...room("a", ["h1"]),
			...roomKeys("a", b),
			harnesses: [{ id: "h1", ...harnessKeys("h1", b) } as Harness],
		} as Room;
		const prev = [room("a", ["h1"]), onB];
		expect(goneHarnessIds(prev, [onB])).toEqual([hk("h1")]);
	});
});

describe("goneHarnessIds", () => {
	it("lists a removed harness", () => {
		const prev = [room("a", ["h1", "h2"])];
		const next = [room("a", ["h1"])];
		expect(goneHarnessIds(prev, next)).toEqual([hk("h2")]);
	});

	it("lists every harness of an archived room", () => {
		const prev = [room("a", ["h1", "h2"]), room("b", ["h3"])];
		const next = [room("a", ["h1", "h2"], { archived: 9 }), room("b", ["h3"])];
		expect(goneHarnessIds(prev, next)).toEqual([hk("h1"), hk("h2")]);
	});

	it("lists harnesses of a removed room, and nothing when unchanged", () => {
		const prev = [room("a", ["h1"])];
		expect(goneHarnessIds(prev, [])).toEqual([hk("h1")]);
		expect(goneHarnessIds(prev, prev)).toEqual([]);
	});

	it("does not list harnesses of rooms archived before", () => {
		const prev = [room("a", ["h1"], { archived: 1 })];
		expect(goneHarnessIds(prev, [])).toEqual([]);
	});
});
