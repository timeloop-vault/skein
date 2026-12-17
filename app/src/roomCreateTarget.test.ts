import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import { createTargetDaemon } from "./roomCreateTarget.ts";

const local = asDaemonId("d-local");
const remote = asDaemonId("d-remote");

describe("createTargetDaemon", () => {
	it("uses the active room's daemon", () => {
		expect(createTargetDaemon(roomKey(remote, "r1"), local)).toBe(remote);
	});
	it("falls back to the local daemon with no active room", () => {
		expect(createTargetDaemon("", local)).toBe(local);
	});
	it("throws when there is neither", () => {
		expect(() => createTargetDaemon("", null)).toThrow("no daemon");
	});
});
