import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "../daemonKeys.ts";
import type { HostPresence } from "./hostPresence.ts";
import { isOfflineDaemon, isOfflineRoom, isOfflineRoomKey } from "./offlineRoom.ts";

const local = asDaemonId("local");
const host = asDaemonId("host");
const card = { kind: "offline", title: "", body: "", action: "none" } as const;

function presenceOf(p: HostPresence) {
	return (d: typeof host): HostPresence | null => (d === host ? p : null);
}

describe("isOfflineRoomKey", () => {
	it("reads the daemon out of the key", () => {
		const p = presenceOf({ kind: "dimmed", card });
		expect(isOfflineRoomKey(roomKey(host, "r1"), p)).toBe(true);
		expect(isOfflineRoomKey(roomKey(local, "r1"), p)).toBe(false);
	});
});

describe("isOfflineRoom", () => {
	it("is false for the local daemon", () => {
		expect(isOfflineRoom({ daemon: local }, presenceOf({ kind: "dimmed", card }))).toBe(false);
	});
	it("is false for a live host", () => {
		expect(isOfflineRoom({ daemon: host }, presenceOf({ kind: "live" }))).toBe(false);
	});
	it("is true for a dimmed or hidden host", () => {
		expect(isOfflineRoom({ daemon: host }, presenceOf({ kind: "dimmed", card }))).toBe(true);
		expect(isOfflineDaemon(host, presenceOf({ kind: "hidden" }))).toBe(true);
	});
});
