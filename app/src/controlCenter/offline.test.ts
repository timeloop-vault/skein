import { describe, expect, it } from "vitest";
import { roomKey } from "../daemonKeys.ts";
import { TEST_DAEMON } from "../testDaemon.ts";
import { guardOffline, type RoomSnapshot, roomAttention } from "./model.ts";

const key = roomKey(TEST_DAEMON, "r1");

// What was fetched while the host was connected: approved, nothing stale.
const fetched: RoomSnapshot = {
	roomKey: key,
	harnesses: [],
	signoff: { approved: true, stale: true, unresolvedCount: 2, unaddressedCount: 1 },
	lastStatus: { body: "status: review - done", createdMs: 1 },
	branch: "feature",
};

describe("guardOffline", () => {
	it("keeps a connected room's snapshot as it is", () => {
		expect(guardOffline(fetched, false)).toBe(fetched);
	});

	it("drops a sign-off fetched while the host was connected", () => {
		const snap = guardOffline(fetched, true);
		expect(snap.signoff).toBeNull();
		expect(snap.lastStatus).toBeNull();
		expect(snap.branch).toBeNull();
		expect(snap.offline).toBe(true);
	});

	it("never ranks an offline room on a sign-off, even one left in the snapshot", () => {
		const attention = roomAttention({ ...fetched, offline: true });
		expect(attention.rank).toBe("idle");
		expect(attention.reason).not.toMatch(/sign-off|review/);
	});
});
