import { describe, expect, it } from "vitest";
import { createRoomsProjection } from "./roomsProjection.ts";
import type { RoomChange, RoomsChanged } from "./roomsWire.ts";
import type { Harness, Room } from "./types.ts";

const harness = (id: string, extra: Record<string, unknown> = {}): Harness =>
	({ id, kind: "shell", name: id, ...extra }) as unknown as Harness;
const room = (
	id: string,
	hs: Harness[] = [harness("h1")],
	extra: Record<string, unknown> = {},
): Room =>
	({
		id,
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: hs,
		activeHarnessId: hs[0]?.id ?? "",
		...extra,
	}) as unknown as Room;
const ids = (rs: readonly Room[]) => rs.map((r) => r.id);
const put = (r: Room): RoomChange => ({ type: "roomPut", room: r });
const ev = (changes: RoomChange[], seq?: number, origin = "o"): RoomsChanged =>
	seq === undefined ? { origin, changes } : { origin, changes, seq };

/** A projection that has finished its first load with `rows` at `seq`. */
function loaded(rows: Room[], seq?: number) {
	const p = createRoomsProjection();
	p.begin();
	p.finish(rows, seq);
	return p;
}

describe("createRoomsProjection", () => {
	it("buffers before the first finish and applies the buffered changes in arrival order", () => {
		const p = createRoomsProjection();
		p.begin();
		expect(p.apply(ev([put(room("n"))], 5))).toBeNull();
		expect(p.apply(ev([put(room("n", [harness("h1")], { name: "N2" }))], 6))).toBeNull();
		const out = p.finish([room("a")], 4);
		expect(ids(out)).toEqual(["a", "n"]);
		expect(out[1]?.name).toBe("N2");
	});

	it("drops a buffered event at or below the load seq and applies one above it", () => {
		const p = createRoomsProjection();
		p.begin();
		p.apply(ev([put(room("low"))], 9));
		p.apply(ev([put(room("edge"))], 10));
		p.apply(ev([put(room("high"))], 11));
		expect(ids(p.finish([room("a")], 10))).toEqual(["a", "high"]);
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
		p.begin();
		p.apply(ev([put(room("x"))]));
		p.apply(ev([put(room("y"))], 0));
		expect(ids(p.finish([room("a")], 10))).toEqual(["a", "x", "y"]);
	});

	it("returns null for an event with an empty changes list, before and after finish", () => {
		const p = createRoomsProjection();
		p.begin();
		expect(p.apply(ev([], 5))).toBeNull();
		p.finish([], 1);
		expect(p.apply(ev([], 6))).toBeNull();
	});

	it("sets no watermark when finish gets seq undefined", () => {
		const p = loaded([room("a")], undefined);
		expect(p.apply(ev([put(room("x"))], 1))).not.toBeNull();
	});

	it("begin again clears the queue and the watermark; the second finish's seq counts", () => {
		const p = createRoomsProjection();
		p.begin();
		p.apply(ev([put(room("gone"))], 20));
		p.begin();
		p.apply(ev([put(room("kept"))], 7));
		p.apply(ev([put(room("covered"))], 5));
		const out = p.finish([room("a")], 5);
		expect(ids(out)).toEqual(["a", "kept"]);
		// The watermark is the second load's.
		expect(p.apply(ev([put(room("z"))], 5))).toBeNull();
		expect(p.apply(ev([put(room("z"))], 6))).not.toBeNull();
		// A begin after a finish clears the watermark and buffers again.
		p.begin();
		expect(p.apply(ev([put(room("q"))], 1))).toBeNull();
		expect(ids(p.finish([], undefined))).toEqual(["q"]);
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
		p.begin();
		expect(p.finish([], 3)).toEqual([]);
	});

	it("finish with empty rows and a buffered roomPut returns that room", () => {
		const p = createRoomsProjection();
		p.begin();
		p.apply(ev([put(room("n"))], 5));
		expect(ids(p.finish([], 4))).toEqual(["n"]);
	});

	it("a second finish in a row (StrictMode) uses its own rows and seq, covering events applied between", () => {
		const p = createRoomsProjection();
		p.begin();
		p.finish([room("a")], 10);
		// Applied between the two loads: above the first seq.
		expect(p.apply(ev([put(room("x"))], 12))).not.toBeNull();
		const out = p.finish([room("a"), room("x")], 12);
		expect(ids(out)).toEqual(["a", "x"]);
		expect(p.apply(ev([put(room("x"))], 11))).toBeNull();
		expect(p.apply(ev([put(room("x"))], 12))).toBeNull();
		expect(p.apply(ev([put(room("y"))], 13))).not.toBeNull();
	});

	it("an event right after finish gives an updater that works on the rows finish returned", () => {
		const p = createRoomsProjection();
		p.begin();
		const rows = p.finish([room("a")], 5);
		const up = p.apply(ev([put(room("n"))], 6));
		expect(up).not.toBeNull();
		expect(ids(up?.(rows) ?? [])).toEqual(["a", "n"]);
	});
});
