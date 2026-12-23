import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import type { HostPresence } from "./hosts/hostPresence.ts";
import type { HostPresenceOf } from "./hosts/offlineRoom.ts";
import { createTargetDaemon, initialNewRoomTarget, pendingRoomDaemon } from "./roomCreateTarget.ts";

const local = asDaemonId("d-local");
const remote = asDaemonId("d-remote");

describe("createTargetDaemon", () => {
	it("uses the active room's daemon", () => {
		expect(createTargetDaemon(roomKey(remote, "r1"), local)).toBe(remote);
	});
	it("falls back to the local daemon with no active room", () => {
		expect(createTargetDaemon("", local)).toBe(local);
	});
	it("a folder opened from outside goes to the local daemon whatever room is active (#991)", () => {
		expect(createTargetDaemon(roomKey(remote, "r1"), local, true)).toBe(local);
		expect(createTargetDaemon("", local, true)).toBe(local);
	});
	it("a normal New room with a remote room active stays on that remote", () => {
		expect(createTargetDaemon(roomKey(remote, "r1"), local, false)).toBe(remote);
	});
	it("an unknown local id keeps the old rule for an opened folder", () => {
		expect(createTargetDaemon(roomKey(remote, "r1"), null, true)).toBe(remote);
		expect(() => createTargetDaemon("", null, true)).toThrow("no daemon");
	});
	describe("host presence (#989)", () => {
		const dimmed = { kind: "dimmed", card: {} } as unknown as HostPresence;
		const presence: HostPresenceOf = (d) => (d === remote ? dimmed : null);
		const livePresence: HostPresenceOf = (d) => (d === remote ? { kind: "live" } : null);
		it("a local active room goes local", () => {
			expect(createTargetDaemon(roomKey(local, "r1"), local, false, presence)).toBe(local);
		});
		it("a live host room goes to that host", () => {
			expect(createTargetDaemon(roomKey(remote, "r1"), local, false, livePresence)).toBe(remote);
		});
		it("an offline host room falls back to local", () => {
			expect(createTargetDaemon(roomKey(remote, "r1"), local, false, presence)).toBe(local);
		});
		it("no active room goes local", () => {
			expect(createTargetDaemon("", local, false, presence)).toBe(local);
		});
	});
	it("throws when there is neither", () => {
		expect(() => createTargetDaemon("", null)).toThrow("no daemon");
	});
});

describe("initialNewRoomTarget (#990)", () => {
	it("follows the creation rule", () => {
		expect(initialNewRoomTarget(roomKey(remote, "r1"), local, false)).toBe(remote);
		expect(initialNewRoomTarget(roomKey(remote, "r1"), local, true)).toBe(local);
		expect(initialNewRoomTarget("", local, false)).toBe(local);
	});
	it("is null instead of throwing while the local id is unknown", () => {
		expect(initialNewRoomTarget("", null, false)).toBeNull();
	});
});

describe("pendingRoomDaemon (#449)", () => {
	it("keeps the form's target", () => {
		expect(pendingRoomDaemon(remote, local)).toBe(remote);
	});
	it("resolves no target to the local daemon, where the probes ran", () => {
		expect(pendingRoomDaemon(null, local)).toBe(local);
	});
	it("refuses to start a job with no daemon at all", () => {
		expect(() => pendingRoomDaemon(null, null)).toThrow("no daemon");
	});
});
