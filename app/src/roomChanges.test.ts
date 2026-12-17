import { describe, expect, it } from "vitest";
import { asDaemonId } from "./daemonKeys.ts";
import { applyRoomChanges } from "./roomChanges.ts";
import { toClientRoom, toWireRoom } from "./roomKeys.ts";
import type { RoomChange } from "./roomsWire.ts";
import type { Room, WireHarness, WireRoom } from "./types.ts";

const D1 = asDaemonId("d1");
const D2 = asDaemonId("d2");

const harness = (id: string, extra: Record<string, unknown> = {}): WireHarness =>
	({ id, kind: "shell", name: id, ...extra }) as unknown as WireHarness;
const wroom = (
	id: string,
	hs: WireHarness[] = [harness("h1")],
	extra: Record<string, unknown> = {},
): WireRoom =>
	({
		id,
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: hs,
		activeHarnessId: hs[0]?.id ?? "",
		...extra,
	}) as unknown as WireRoom;
const room = (
	id: string,
	hs: WireHarness[] = [harness("h1")],
	extra: Record<string, unknown> = {},
	daemon = D1,
): Room => toClientRoom(daemon, wroom(id, hs, extra));
const apply = (rooms: readonly Room[], changes: readonly RoomChange[], daemon = D1): Room[] =>
	applyRoomChanges(rooms, daemon, changes);
const ids = (rs: Room[]) => rs.map((r) => r.id);

describe("applyRoomChanges", () => {
	it("roomPut replaces in place", () => {
		const out = apply(
			[room("a"), room("b"), room("c")],
			[{ type: "roomPut", room: wroom("b", [harness("h1")], { name: "B2" }) }],
		);
		expect(ids(out)).toEqual(["a", "b", "c"]);
		expect(out[1]?.name).toBe("B2");
	});

	it("roomPut replaces: local-only keys are gone, cleared fields are cleared", () => {
		const local = room("a", [harness("h1", { localOnly: 7 })], {
			localRoomOnly: "x",
			archived: 5,
		});
		const remote = room("a", [harness("h1", { name: "new" })], { name: "A2" });
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		const r = out[0] as unknown as Record<string, unknown>;
		expect(r.localRoomOnly).toBeUndefined();
		expect(r.archived).toBeUndefined();
		expect(r.name).toBe("A2");
		const h = out[0]?.harnesses[0] as unknown as Record<string, unknown>;
		expect(h.localOnly).toBeUndefined();
		expect(h.name).toBe("new");
	});

	it("roomPut adopts the remote harness list (adds, drops, orders)", () => {
		const local = room("a", [harness("x"), harness("y")]);
		const remote = room("a", [harness("z"), harness("y")]);
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		expect(out[0]?.harnesses.map((h) => h.id)).toEqual(["z", "y"]);
	});

	it("roomPut of an unknown id appends", () => {
		const out = apply([room("a")], [{ type: "roomPut", room: wroom("n") }]);
		expect(ids(out)).toEqual(["a", "n"]);
	});

	it("roomRemoved removes, and is a no-op for an absent id", () => {
		const start = [room("a"), room("b")];
		expect(ids(apply(start, [{ type: "roomRemoved", roomId: "a" }]))).toEqual(["b"]);
		const out = apply(start, [{ type: "roomRemoved", roomId: "zzz" }]);
		expect(out).toBe(start);
	});

	it("roomsOrder ignores unknown ids and keeps unlisted rooms after the listed ones", () => {
		const out = apply(
			[room("a"), room("b"), room("c"), room("d")],
			[{ type: "roomsOrder", roomIds: ["c", "ghost", "a"] }],
		);
		expect(ids(out)).toEqual(["c", "a", "b", "d"]);
	});

	it("is idempotent", () => {
		const changes = [
			{ type: "roomPut" as const, room: wroom("b", [harness("h1")], { name: "B2" }) },
			{ type: "roomPut" as const, room: wroom("n") },
			{ type: "roomRemoved" as const, roomId: "c" },
			{ type: "roomsOrder" as const, roomIds: ["n", "b", "a"] },
		];
		const once = apply([room("a"), room("b"), room("c")], changes);
		const twice = apply(once, changes);
		expect(twice).toEqual(once);
		expect(twice).toBe(once);
	});

	it("returns the same array when nothing changed", () => {
		const a = room("a");
		const b = room("b");
		const start = [a, b];
		const out = apply(start, [
			{ type: "roomPut", room: toWireRoom(a) },
			{ type: "roomsOrder", roomIds: ["a", "b"] },
			{ type: "roomRemoved", roomId: "nope" },
		]);
		expect(out).toBe(start);
		expect(out[0]).toBe(a);
	});

	it("keeps the reference of untouched rooms", () => {
		const a = room("a");
		const b = room("b");
		const c = room("c");
		const out = apply(
			[a, b, c],
			[{ type: "roomPut", room: wroom("b", [harness("h1")], { name: "B2" }) }],
		);
		expect(out[0]).toBe(a);
		expect(out[1]).not.toBe(b);
		expect(out[2]).toBe(c);
	});

	it("a roomPut lacking optional fields clears them (room and harness)", () => {
		const local = room("a", [harness("h1", { sessionId: "s1" })], {
			archived: 5,
			closedBy: { roomId: "x" },
		});
		const remote = room("a", [harness("h1")]);
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		const r = out[0] as unknown as Record<string, unknown>;
		expect(r.archived).toBeUndefined();
		expect(r.closedBy).toBeUndefined();
		const h = out[0]?.harnesses[0] as unknown as Record<string, unknown> | undefined;
		expect(h).toBeDefined();
		expect(h?.sessionId).toBeUndefined();
	});

	it("a roomPut replaces restartGen / desiredRun and clears launch with the remote's (#759)", () => {
		const local = room("a", [
			harness("h1", { launch: { mode: "shell", argv: ["sh"] }, shellClaim: { sessionId: "s" } }),
		]);
		const remote = room("a", [harness("h1", { restartGen: 1, desiredRun: "running" })]);
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		const h = out[0]?.harnesses[0];
		expect(h?.restartGen).toBe(1);
		expect(h).not.toHaveProperty("launch");
		expect(h).not.toHaveProperty("shellClaim");
	});

	it("an identical roomPut keeps the room and harness references", () => {
		const local = room("a", [harness("h1", { restartGen: 4 })]);
		const remote = room("a", [harness("h1", { restartGen: 4 })]);
		const start = [local];
		const out = apply(start, [{ type: "roomPut", room: remote }]);
		expect(out).toBe(start);
		expect(out[0]).toBe(local);
		expect(out[0]?.harnesses[0]).toBe(local.harnesses[0]);
	});

	it("keeps harness references that did not change within a put room", () => {
		const local = room("a", [harness("h1"), harness("h2")]);
		const h1 = local.harnesses[0];
		const remote = room("a", [harness("h1"), harness("h2", { name: "new" })]);
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		expect(out[0]?.harnesses[0]).toBe(h1);
	});
});

describe("applyRoomChanges: daemon-owned harness keys (#755)", () => {
	it.each(["sessionId", "opencodeVersion"])(
		"a roomPut differing only in %s replaces the local harness",
		(key) => {
			const local = room("a", [harness("h1")]);
			const remote = room("a", [harness("h1", { [key]: "v" })]);
			const oldH = local.harnesses[0];
			const out = apply([local], [{ type: "roomPut", room: remote }]);
			const h = out[0]?.harnesses[0] as unknown as Record<string, unknown>;
			expect(h[key]).toBe("v");
			expect(out[0]?.harnesses[0]).not.toBe(oldH);
		},
	);

	it("an identical remote harness keeps identity", () => {
		const local = room("a", [harness("h1", { sessionId: "s", opencodeVersion: "1" })]);
		const remote = room("a", [harness("h1", { sessionId: "s", opencodeVersion: "1" })]);
		const oldH = local.harnesses[0];
		const out = apply([local], [{ type: "roomPut", room: remote }]);
		expect(out[0]?.harnesses[0]).toBe(oldH);
	});
});

describe("applyRoomChanges: two daemons with the same ids (#986)", () => {
	const aRoom = (extra: Record<string, unknown> = {}) => room("r", [harness("h1")], extra, D1);
	const bRoom = (extra: Record<string, unknown> = {}) => room("r", [harness("h1")], extra, D2);

	it("keys the same room id differently per daemon", () => {
		const a = aRoom();
		const b = bRoom();
		expect(a.key).not.toBe(b.key);
		expect(a.harnesses[0]?.key).not.toBe(b.harnesses[0]?.key);
		const out = apply([a], [{ type: "roomPut", room: wroom("r") }], D2);
		expect(out).toHaveLength(2);
		expect(out[0]).toBe(a);
		expect(out[1]?.daemon).toBe(D2);
	});

	it("a roomPut from one daemon replaces only its own room", () => {
		const a = aRoom();
		const b = bRoom();
		const out = apply(
			[a, b],
			[{ type: "roomPut", room: wroom("r", [harness("h1")], { name: "N" }) }],
		);
		expect(out[0]?.name).toBe("N");
		expect(out[1]).toBe(b);
	});

	it("a roomRemoved from one daemon leaves the other's room", () => {
		const a = aRoom();
		const b = bRoom();
		const out = apply([a, b], [{ type: "roomRemoved", roomId: "r" }], D1);
		expect(out).toEqual([b]);
		expect(out[0]).toBe(b);
	});

	it("roomsOrder reorders one daemon's rooms among their own slots", () => {
		const a1 = room("x", [], {}, D1);
		const b1 = room("x", [], {}, D2);
		const a2 = room("y", [], {}, D1);
		const b2 = room("y", [], {}, D2);
		const out = apply([a1, b1, a2, b2], [{ type: "roomsOrder", roomIds: ["y", "x"] }], D1);
		expect(out).toEqual([a2, b1, a1, b2]);
		expect(out[1]).toBe(b1);
		expect(out[3]).toBe(b2);
	});

	it("roomsOrder of one daemon never moves another's rooms when nothing changes", () => {
		const state = [aRoom(), bRoom()];
		expect(apply(state, [{ type: "roomsOrder", roomIds: ["r"] }], D2)).toBe(state);
	});
});
