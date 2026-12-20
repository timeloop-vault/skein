import { describe, expect, it } from "vitest";
import { asDaemonId } from "./daemonKeys.ts";
import { toClientRoom } from "./roomKeys.ts";
import { createRoomsProjection } from "./roomsProjection.ts";
import type { RoomsChanged } from "./roomsWire.ts";
import type { Room, WireRoom } from "./types.ts";

const LOCAL = asDaemonId("local");
const A = asDaemonId("a");
const B = asDaemonId("b");

const wroom = (id: string): WireRoom =>
	({
		id,
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
	}) as unknown as WireRoom;
const room = (daemon: typeof A, id: string): Room => toClientRoom(daemon, wroom(id));
const keys = (rs: readonly Room[]) => rs.map((r) => r.key);
const put = (daemon: string, id: string, seq: number): RoomsChanged => ({
	origin: "o",
	daemon,
	seq,
	changes: [{ type: "roomPut", room: wroom(id) }],
});

describe("replace", () => {
	it("swaps one daemon's rooms and drops its events until the next begin", () => {
		const p = createRoomsProjection();
		p.begin(A);
		let rooms = p.finish(A, [wroom("x")], 1)([room(LOCAL, "l1")]);
		expect(keys(rooms)).toEqual(["local/l1", "a/x"]);

		rooms = p.replace(A, [room(A, "stub")])(rooms);
		expect(keys(rooms)).toEqual(["local/l1", "a/stub"]);
		expect(p.apply(put("a", "late", 9))).toBeNull();

		p.begin(A);
		expect(p.apply(put("a", "queued", 10))).toBeNull(); // queued, not applied
		rooms = p.finish(A, [wroom("x")], 2)(rooms);
		expect(keys(rooms)).toEqual(["local/l1", "a/x", "a/queued"]);
		const update = p.apply(put("a", "live", 11));
		expect(update).not.toBeNull();
	});

	it("leaves the local rooms and other hosts untouched, and can empty a daemon", () => {
		const p = createRoomsProjection();
		const prev = [room(LOCAL, "l1"), room(A, "x"), room(B, "y")];
		const next = p.replace(A, [])(prev);
		expect(keys(next)).toEqual(["local/l1", "b/y"]);
		expect(next[0]).toBe(prev[0]);
		expect(next[1]).toBe(prev[2]);
	});
});

describe("room order across daemons", () => {
	it("keeps local first, then hosts in list order, each in its own order", () => {
		const p = createRoomsProjection();
		p.setHostOrder([A, B]);
		let rooms: Room[] = [];
		rooms = p.replace(B, [room(B, "b2"), room(B, "b1")])(rooms);
		rooms = p.replace(A, [room(A, "a1")])(rooms);
		p.begin(LOCAL);
		rooms = p.finish(LOCAL, [wroom("l2"), wroom("l1")], 1)(rooms);
		expect(keys(rooms)).toEqual(["local/l2", "local/l1", "a/a1", "b/b2", "b/b1"]);
	});

	it("a room a host creates later does not land after another host's", () => {
		const p = createRoomsProjection();
		p.setHostOrder([A, B]);
		p.begin(A);
		let rooms = p.finish(A, [wroom("a1")], 1)([]);
		rooms = p.replace(B, [room(B, "b1")])(rooms);
		const update = p.apply(put("a", "a2", 2));
		rooms = update?.(rooms) ?? rooms;
		expect(keys(rooms)).toEqual(["a/a1", "a/a2", "b/b1"]);
	});

	it("setHostOrder reorders rooms already in state, and keeps the reference when nothing moves", () => {
		const p = createRoomsProjection();
		const rooms = [room(LOCAL, "l"), room(A, "a"), room(B, "b")];
		const same = p.setHostOrder([A, B])(rooms);
		expect(keys(same)).toEqual(keys(rooms));
		const flipped = p.setHostOrder([B, A])(rooms);
		expect(keys(flipped)).toEqual(["local/l", "b/b", "a/a"]);
	});

	it("an apply that changes nothing returns the same reference", () => {
		const p = createRoomsProjection();
		p.begin(A);
		const rooms = p.finish(A, [wroom("x")], 1)([]);
		const update = p.apply({
			origin: "o",
			daemon: "a",
			seq: 2,
			changes: [{ type: "roomPut", room: wroom("x") }],
		});
		expect(update?.(rooms)).toBe(rooms);
	});
});
