import { describe, expect, it } from "vitest";
import { pickBootRoom } from "./lastActiveRoom.ts";
import type { Room } from "./types.ts";

const room = (id: string, archived?: number): Room =>
	({ id, ...(archived !== undefined ? { archived } : {}) }) as unknown as Room;

const none = new Set<string>();

describe("pickBootRoom", () => {
	const rooms = [room("a"), room("b"), room("c", 5)];

	it("returns the remembered open room", () => {
		expect(pickBootRoom(rooms, "b", none)).toBe("b");
	});
	it("falls back when the remembered room is archived", () => {
		expect(pickBootRoom(rooms, "c", none)).toBe("a");
	});
	it("falls back when the remembered room is gone", () => {
		expect(pickBootRoom(rooms, "zzz", none)).toBe("a");
	});
	it("falls back when the remembered room is gated", () => {
		expect(pickBootRoom(rooms, "b", new Set(["b"]))).toBe("a");
	});
	it("falls back with nothing remembered", () => {
		expect(pickBootRoom(rooms, null, none)).toBe("a");
	});
	it("returns undefined when every room is archived", () => {
		expect(pickBootRoom([room("a", 1), room("b", 2)], "a", none)).toBeUndefined();
	});
	it("skips an archived first room", () => {
		expect(pickBootRoom([room("a", 1), room("b")], null, none)).toBe("b");
	});
});
