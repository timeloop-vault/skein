import { describe, expect, it } from "vitest";
import { roomKey } from "./daemonKeys.ts";
import { pickBootRoom } from "./lastActiveRoom.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

const room = (id: string, archived?: number): Room =>
	({ id, ...roomKeys(id), ...(archived !== undefined ? { archived } : {}) }) as unknown as Room;

const none = new Set<ReturnType<typeof roomKey>>();
const R = (id: string) => roomKey(TEST_DAEMON, id);

describe("pickBootRoom", () => {
	const rooms = [room("a"), room("b"), room("c", 5)];

	it("returns the remembered open room", () => {
		expect(pickBootRoom(rooms, R("b"), none)).toBe(R("b"));
	});
	it("falls back when the remembered room is archived", () => {
		expect(pickBootRoom(rooms, R("c"), none)).toBe(R("a"));
	});
	it("falls back when the remembered room is gone", () => {
		expect(pickBootRoom(rooms, R("zzz"), none)).toBe(R("a"));
	});
	it("does not match another daemon's room with the same id", () => {
		expect(pickBootRoom(rooms, roomKey("other" as never, "b"), none)).toBe(R("a"));
	});
	it("falls back when the remembered room is gated", () => {
		expect(pickBootRoom(rooms, R("b"), new Set([R("b")]))).toBe(R("a"));
	});
	it("falls back with nothing remembered", () => {
		expect(pickBootRoom(rooms, null, none)).toBe(R("a"));
	});
	it("returns undefined when every room is archived", () => {
		expect(pickBootRoom([room("a", 1), room("b", 2)], R("a"), none)).toBeUndefined();
	});
	it("skips an archived first room", () => {
		expect(pickBootRoom([room("a", 1), room("b")], null, none)).toBe(R("b"));
	});
});
