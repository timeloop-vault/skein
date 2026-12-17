import { describe, expect, it, vi } from "vitest";
import { asDaemonId } from "./daemonKeys.ts";
import { toClientRoom, toWireRoom } from "./roomKeys.ts";
import { createRoomsProjection } from "./roomsProjection.ts";
import type { RoomChange, RoomsChanged } from "./roomsWire.ts";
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
const ids = (rs: readonly Room[]) => rs.map((r) => r.id);
const put = (r: Room): RoomChange => ({ type: "roomPut", room: toWireRoom(r) });
const ev = (
	changes: RoomChange[],
	seq?: number,
	origin = "o",
	daemon: string = D1,
): RoomsChanged =>
	seq === undefined ? { origin, changes, daemon } : { origin, changes, seq, daemon };
const wires = (rows: readonly Room[]) => rows.map(toWireRoom);

/** `finish` for the daemon, applied to `prev`. */
function fin(
	p: ReturnType<typeof createRoomsProjection>,
	rows: Room[],
	seq?: number,
	daemon = D1,
	prev: readonly Room[] = [],
): Room[] {
	return p.finish(daemon, wires(rows), seq)(prev);
}

/** A projection that has finished its first load with `rows` at `seq`. */
function loaded(rows: Room[], seq?: number) {
	const p = createRoomsProjection();
	p.begin(D1);
	p.finish(D1, wires(rows), seq);
	return p;
}

describe("createRoomsProjection", () => {
	it("buffers before the first finish and applies the buffered changes in arrival order", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		expect(p.apply(ev([put(room("n"))], 5))).toBeNull();
		expect(p.apply(ev([put(room("n", [harness("h1")], { name: "N2" }))], 6))).toBeNull();
		const out = fin(p, [room("a")], 4);
		expect(ids(out)).toEqual(["a", "n"]);
		expect(out[1]?.name).toBe("N2");
	});

	it("drops a buffered event at or below the load seq and applies one above it", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.apply(ev([put(room("low"))], 9));
		p.apply(ev([put(room("edge"))], 10));
		p.apply(ev([put(room("high"))], 11));
		expect(ids(fin(p, [room("a")], 10))).toEqual(["a", "high"]);
	});

	it("after finish, an event at or below the watermark returns null and one above returns an updater", () => {
		const p = loaded([room("a")], 10);
		expect(p.apply(ev([put(room("x"))], 9))).toBeNull();
		expect(p.apply(ev([put(room("x"))], 10))).toBeNull();
		const up = p.apply(ev([put(room("x"))], 11));
		expect(up).not.toBeNull();
		expect(ids(up?.([room("a")]) ?? [])).toEqual(["a", "x"]);
	});

	it("never treats an event with no seq or seq 0 as covered after finish", () => {
		const p = loaded([room("a")], 10);
		expect(p.apply(ev([put(room("x"))]))).not.toBeNull();
		expect(p.apply(ev([put(room("y"))], 0))).not.toBeNull();
	});

	it("keeps a buffered event with no seq or seq 0", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.apply(ev([put(room("x"))]));
		p.apply(ev([put(room("y"))], 0));
		expect(ids(fin(p, [room("a")], 10))).toEqual(["a", "x", "y"]);
	});

	it("returns null for an event with an empty changes list, before and after finish", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		expect(p.apply(ev([], 5))).toBeNull();
		fin(p, [], 1);
		expect(p.apply(ev([], 6))).toBeNull();
	});

	it("sets no watermark when finish gets seq undefined", () => {
		const p = loaded([room("a")], undefined);
		expect(p.apply(ev([put(room("x"))], 1))).not.toBeNull();
	});

	it("begin again clears the queue and the watermark; the second finish's seq counts", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.apply(ev([put(room("gone"))], 20));
		p.begin(D1);
		p.apply(ev([put(room("kept"))], 7));
		p.apply(ev([put(room("covered"))], 5));
		const out = fin(p, [room("a")], 5);
		expect(ids(out)).toEqual(["a", "kept"]);
		// The watermark is the second load's.
		expect(p.apply(ev([put(room("z"))], 5))).toBeNull();
		expect(p.apply(ev([put(room("z"))], 6))).not.toBeNull();
		// A begin after a finish clears the watermark and buffers again.
		p.begin(D1);
		expect(p.apply(ev([put(room("q"))], 1))).toBeNull();
		expect(ids(fin(p, [], undefined))).toEqual(["q"]);
	});

	it("returns a pure, reusable updater that does not mutate its input", () => {
		const p = loaded([], 1);
		const up = p.apply(
			ev([put(room("n")), { type: "roomsOrder", roomIds: ["n", "a"] }, put(room("b"))], 2),
		);
		const input = [room("a")];
		const snapshot = structuredClone(input);
		const first = up?.(input);
		const second = up?.(input);
		expect(first).toEqual(second);
		expect(input).toEqual(snapshot);
		expect(input).toHaveLength(1);
	});

	it("keeps the same room object when an event re-puts an identical room", () => {
		const a = room("a");
		const b = room("b");
		const state = [a, b];
		const p = loaded(state, 1);
		const out = p.apply(ev([put(structuredClone(a))], 2))?.(state);
		expect(out?.[0]).toBe(a);
		expect(out?.[1]).toBe(b);
	});

	it("returns the same array for a no-op event", () => {
		const a = room("a");
		const state = [a];
		const p = loaded(state, 1);
		const out = p.apply(ev([put(structuredClone(a))], 2))?.(state);
		expect(out).toBe(state);
	});

	it("keeps an untouched room's identity when another room changes", () => {
		const a = room("a");
		const b = room("b");
		const state = [a, b];
		const p = loaded(state, 1);
		const out = p.apply(ev([put(room("b", [harness("h1")], { name: "B2" }))], 2))?.(state);
		expect(out?.[0]).toBe(a);
		expect(out?.[1]?.name).toBe("B2");
	});

	it("applies roomPut for a new room, roomPut for an existing room, roomRemoved and roomsOrder", () => {
		const state = [room("a"), room("b"), room("c")];
		const p = loaded(state, 1);
		const created = p.apply(ev([put(room("n"))], 2))?.(state);
		expect(ids(created ?? [])).toEqual(["a", "b", "c", "n"]);
		const replaced = p.apply(ev([put(room("b", [harness("h1")], { name: "B2" }))], 3))?.(state);
		expect(ids(replaced ?? [])).toEqual(["a", "b", "c"]);
		expect(replaced?.[1]?.name).toBe("B2");
		const removed = p.apply(ev([{ type: "roomRemoved", roomId: "b" }], 4))?.(state);
		expect(ids(removed ?? [])).toEqual(["a", "c"]);
		const ordered = p.apply(ev([{ type: "roomsOrder", roomIds: ["c", "a", "b"] }], 5))?.(state);
		expect(ids(ordered ?? [])).toEqual(["c", "a", "b"]);
	});

	it("applies events from any origin", () => {
		const p = loaded([], 1);
		const one = p.apply(ev([put(room("x"))], 2, "webview-1"));
		const two = p.apply(ev([put(room("y"))], 3, "daemon-agent"));
		expect(one).not.toBeNull();
		expect(two).not.toBeNull();
		expect(ids(two?.(one?.([]) ?? []) ?? [])).toEqual(["x", "y"]);
	});

	it("ignores key order when comparing a re-put room with state", () => {
		const a = room("a", [harness("h1", { x: 1, y: 2 })], { alpha: 1, beta: { p: 1, q: 2 } });
		const reordered = {
			beta: { q: 2, p: 1 },
			alpha: 1,
			harnesses: [{ y: 2, x: 1, name: "h1", kind: "shell", id: "h1" }],
			activeHarnessId: "h1",
			badge: 0,
			status: "idle",
			task: "",
			name: "a",
			id: "a",
		} as unknown as Room;
		const state = [a];
		const p = loaded(state, 1);
		const out = p.apply(ev([put(reordered)], 2))?.(state);
		expect(out?.[0]).toBe(a);
	});

	it("finish with empty rows and nothing buffered returns an empty array", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		expect(fin(p, [], 3)).toEqual([]);
	});

	it("finish with empty rows and a buffered roomPut returns that room", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.apply(ev([put(room("n"))], 5));
		expect(ids(fin(p, [], 4))).toEqual(["n"]);
	});

	it("a second finish in a row (StrictMode) uses its own rows and seq, covering events applied between", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		fin(p, [room("a")], 10);
		// Applied between the two loads: above the first seq.
		expect(p.apply(ev([put(room("x"))], 12))).not.toBeNull();
		const out = fin(p, [room("a"), room("x")], 12);
		expect(ids(out)).toEqual(["a", "x"]);
		expect(p.apply(ev([put(room("x"))], 11))).toBeNull();
		expect(p.apply(ev([put(room("x"))], 12))).toBeNull();
		expect(p.apply(ev([put(room("y"))], 13))).not.toBeNull();
	});

	it("an event right after finish gives an updater that works on the rows finish returned", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		const rows = fin(p, [room("a")], 5);
		const up = p.apply(ev([put(room("n"))], 6));
		expect(up).not.toBeNull();
		expect(ids(up?.(rows) ?? [])).toEqual(["a", "n"]);
	});
});

describe("createRoomsProjection: several daemons (#986)", () => {
	// Both daemons hold a room "r" with a harness "h1".
	const dr = (daemon: typeof D1, extra: Record<string, unknown> = {}) =>
		room("r", [harness("h1")], extra, daemon);

	it("keeps both rooms, with different keys, when two daemons load the same ids", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		const afterA = fin(p, [dr(D1)], 1, D1, []);
		const both = fin(p, [dr(D2)], 1, D2, afterA);
		expect(both).toHaveLength(2);
		expect(both[0]?.key).not.toBe(both[1]?.key);
		expect(both[0]?.harnesses[0]?.key).not.toBe(both[1]?.harnesses[0]?.key);
		expect(both[0]).toBe(afterA[0]);
	});

	it("finish replaces only that daemon's rooms and keeps the others' objects", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		const a = dr(D1);
		const b = dr(D2);
		const out = fin(p, [dr(D1, { name: "new" })], 1, D1, [a, b]);
		expect(out).toHaveLength(2);
		expect(out[0]?.name).toBe("new");
		expect(out[1]).toBe(b);
	});

	it("a change from daemon A leaves daemon B's room untouched", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		const a = dr(D1);
		const b = dr(D2);
		p.finish(D1, wires([a]), 1);
		p.finish(D2, wires([b]), 1);
		const state = [a, b];
		const put1 = p.apply(ev([put(dr(D1, { name: "N" }))], 2, "o", D1))?.(state);
		expect(put1?.[0]?.name).toBe("N");
		expect(put1?.[1]).toBe(b);
		const removed = p.apply(ev([{ type: "roomRemoved", roomId: "r" }], 3, "o", D1))?.(state);
		expect(removed).toEqual([b]);
		expect(removed?.[0]).toBe(b);
		const ordered = p.apply(ev([{ type: "roomsOrder", roomIds: ["r"] }], 4, "o", D1))?.(state);
		expect(ordered).toBe(state);
	});

	it("a daemon's watermark does not drop another daemon's lower seq", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		p.finish(D1, [], 100);
		p.finish(D2, [], 5);
		expect(p.apply(ev([put(room("x", [], {}, D1))], 50, "o", D1))).toBeNull();
		expect(p.apply(ev([put(room("x", [], {}, D2))], 6, "o", D2))).not.toBeNull();
		expect(p.apply(ev([put(room("x", [], {}, D2))], 5, "o", D2))).toBeNull();
	});

	it("queues an event for a daemon still loading and replays it after its finish", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		p.finish(D1, [], 1);
		expect(p.apply(ev([put(room("late", [], {}, D2))], 9, "o", D2))).toBeNull();
		// D1 is loaded, so its events apply while D2 is still buffering.
		expect(p.apply(ev([put(room("x"))], 2, "o", D1))).not.toBeNull();
		const out = fin(p, [dr(D2)], 4, D2, []);
		expect(out.map((r) => r.id)).toEqual(["r", "late"]);
		expect(out.every((r) => r.daemon === D2)).toBe(true);
	});

	it("begin(daemon) resets only that daemon", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		p.finish(D1, [], 10);
		p.finish(D2, [], 10);
		p.begin(D2);
		expect(p.apply(ev([put(room("a", [], {}, D2))], 11, "o", D2))).toBeNull();
		expect(p.apply(ev([put(room("a"))], 11, "o", D1))).not.toBeNull();
		expect(p.apply(ev([put(room("a"))], 9, "o", D1))).toBeNull();
		expect(fin(p, [], 10, D2).map((r) => r.id)).toEqual(["a"]);
	});

	it("a retry of A's load leaves B's finished slot and rooms untouched", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D2);
		const state = fin(p, [dr(D2)], 5, D2, fin(p, [dr(D1)], 1, D1, []));
		const b = state.find((r) => r.daemon === D2);
		p.begin(D1);
		// B still applies live while A reloads; A's events queue.
		const up = p.apply(ev([put(room("x", [], {}, D2))], 6, "o", D2));
		expect(up).not.toBeNull();
		expect(p.apply(ev([put(room("y"))], 2, "o", D1))).toBeNull();
		const out = fin(p, [dr(D1)], 1, D1, state);
		expect(out.find((r) => r.daemon === D2)).toBe(b);
		expect(ids(out)).toEqual(["r", "r", "y"]);
	});

	it("drops an event from a daemon that never began and retains nothing", () => {
		const p = createRoomsProjection();
		expect(p.apply(ev([put(room("n", [], {}, D2))], 9, "o", D2))).toBeNull();
		p.begin(D2);
		expect(fin(p, [], 1, D2)).toEqual([]);
	});

	it("queues events during a daemon's load and replays those above its watermark", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.apply(ev([put(room("old"))], 4));
		p.apply(ev([put(room("new"))], 6));
		expect(ids(fin(p, [room("a")], 5))).toEqual(["a", "new"]);
	});

	it("StrictMode's double begin/finish yields one consistent state", () => {
		const p = createRoomsProjection();
		p.begin(D1);
		p.begin(D1);
		p.apply(ev([put(room("n"))], 7));
		const first = fin(p, [room("a")], 5);
		const second = fin(p, [room("a")], 5, D1, first);
		expect(ids(second)).toEqual(["a"]);
		expect(p.apply(ev([put(room("n"))], 7))).not.toBeNull();
	});

	it("drops an untagged event with one warning", () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const p = loaded([], 1);
		const untagged: RoomsChanged = { origin: "o", changes: [put(room("a"))], seq: 2 };
		expect(p.apply(untagged)).toBeNull();
		expect(p.apply(untagged)).toBeNull();
		expect(warn).toHaveBeenCalledTimes(1);
		warn.mockRestore();
	});
});
