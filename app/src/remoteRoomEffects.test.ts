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
		expect(repairedActiveRoomId([room("a"), room("b")], R("a"), none)).toBeNull();
	});

	it("leaves an empty selection alone", () => {
		expect(repairedActiveRoomId([room("a")], "", none)).toBeNull();
	});

	it("moves off a room that was archived remotely", () => {
		const rooms = [room("a", [], { archived: 5 }), room("b")];
		expect(repairedActiveRoomId(rooms, R("a"), none)).toBe(R("b"));
	});

	it("moves off a room that was removed", () => {
		expect(repairedActiveRoomId([room("b")], R("a"), none)).toBe(R("b"));
	});

	it("picks the neighbour the user's own close would pick", () => {
		const rooms = [room("a"), room("b", [], { archived: 5 }), room("c")];
		expect(repairedActiveRoomId(rooms, R("b"), none)).toBe(R("a"));
	});

	it("returns empty when no open room is left", () => {
		expect(repairedActiveRoomId([room("a", [], { archived: 1 })], R("a"), none)).toBe("");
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
