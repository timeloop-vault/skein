import { describe, expect, it, vi } from "vitest";
import {
	asDaemonId,
	daemonOfHarness,
	daemonOfRoom,
	type HarnessKey,
	harnessKey,
	harnessKeyOfEvent,
	parseHarnessKey,
	parseRoomKey,
	type RoomKey,
	roomKey,
	sameDaemon,
	splitHarnessKey,
	splitRoomKey,
} from "./daemonKeys.ts";
import type { HarnessColumnProps } from "./HarnessColumn.tsx";

const A = asDaemonId("aaaa-1111");
const B = asDaemonId("bbbb-2222");

describe("asDaemonId", () => {
	it("accepts a plain id", () => {
		expect(asDaemonId("abc")).toBe("abc");
	});
	it("throws on empty or a slash", () => {
		expect(() => asDaemonId("")).toThrow();
		expect(() => asDaemonId("a/b")).toThrow();
	});
});

describe("keys", () => {
	it("round-trips a room key", () => {
		const k = roomKey(A, "r1");
		expect(k).toBe("aaaa-1111/r1");
		expect(splitRoomKey(k)).toEqual({ daemon: A, roomId: "r1" });
		expect(daemonOfRoom(k)).toBe(A);
	});
	it("round-trips a harness key", () => {
		const k = harnessKey(A, "h1");
		expect(splitHarnessKey(k)).toEqual({ daemon: A, harnessId: "h1" });
		expect(daemonOfHarness(k)).toBe(A);
	});
	it("gives two daemons with the same ids different keys", () => {
		expect(roomKey(A, "r1")).not.toBe(roomKey(B, "r1"));
		expect(harnessKey(A, "h1")).not.toBe(harnessKey(B, "h1"));
	});
	it("splits at the first slash", () => {
		const r = roomKey(A, "x/y/z");
		expect(splitRoomKey(r)).toEqual({ daemon: A, roomId: "x/y/z" });
		const h = harnessKey(A, "/lead");
		expect(splitHarnessKey(h)).toEqual({ daemon: A, harnessId: "/lead" });
	});
	it("throws on an empty id", () => {
		expect(() => roomKey(A, "")).toThrow();
		expect(() => harnessKey(A, "")).toThrow();
	});
	it("throws on wrapping a key a second time", () => {
		const rk: string = roomKey(A, "r1");
		const hk: string = harnessKey(A, "h1");
		expect(() => roomKey(A, rk)).toThrow();
		expect(() => harnessKey(A, hk)).toThrow();
	});
});

describe("parse", () => {
	it("accepts daemon/id", () => {
		expect(parseRoomKey("d/r")).toBe("d/r");
		expect(parseHarnessKey("d/a/b")).toBe("d/a/b");
	});
	it("refuses anything else", () => {
		for (const raw of ["", "r1", "/r1", "d/", "/"]) {
			expect(parseRoomKey(raw)).toBeNull();
			expect(parseHarnessKey(raw)).toBeNull();
		}
	});
});

describe("sameDaemon", () => {
	it("compares the daemon part, across room and harness keys", () => {
		expect(sameDaemon(roomKey(A, "r1"), harnessKey(A, "h1"))).toBe(true);
		expect(sameDaemon(roomKey(A, "r1"), roomKey(B, "r1"))).toBe(false);
	});
});

describe("brands (compile-time)", () => {
	it("keeps plain strings and the two key kinds apart", () => {
		const rk = roomKey(A, "r1");
		const hk = harnessKey(A, "h1");
		// @ts-expect-error a plain string is not a RoomKey
		const a: RoomKey = "d/r";
		// @ts-expect-error a plain string is not a HarnessKey
		const b: HarnessKey = "d/h";
		// @ts-expect-error a RoomKey is not a HarnessKey
		const c: HarnessKey = rk;
		// @ts-expect-error a HarnessKey is not a RoomKey
		const d: RoomKey = hk;
		expect([a, b, c, d]).toHaveLength(4);
	});
	it("refuses a key where a bare id is wanted", () => {
		const rk = roomKey(A, "r1");
		const hk = harnessKey(A, "h1");
		// @ts-expect-error a RoomKey is not a bare id
		expect(() => roomKey(A, rk)).toThrow();
		// @ts-expect-error a HarnessKey is not a bare id
		expect(() => harnessKey(A, hk)).toThrow();
	});
	it("keeps the harness column's callbacks on keys", () => {
		const id: string = "h1";
		// @ts-expect-error restart takes a HarnessKey
		const a: Parameters<HarnessColumnProps["onRestartHarness"]>[0] = id;
		// @ts-expect-error reattach takes a HarnessKey
		const b: Parameters<HarnessColumnProps["onReattachTelemetry"]>[0] = id;
		// @ts-expect-error env profile takes a HarnessKey
		const c: Parameters<HarnessColumnProps["onEnvProfileChange"]>[0] = id;
		expect([a, b, c]).toHaveLength(3);
	});
});

describe("harnessKeyOfEvent", () => {
	it("builds the key from the payload's daemon and the bare id", () => {
		expect(harnessKeyOfEvent("x event", "d1", "h1")).toBe(harnessKey(asDaemonId("d1"), "h1"));
	});

	it("drops a payload with no daemon, with one warning", () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		for (const daemon of [undefined, null, "", 7, "a/b"]) {
			expect(harnessKeyOfEvent("x event", daemon, "h1")).toBeNull();
		}
		expect(warn).toHaveBeenCalledTimes(5);
		warn.mockRestore();
	});
});
