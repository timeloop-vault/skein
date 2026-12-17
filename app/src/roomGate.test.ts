import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import { confirmRefusalNotice, gatedRooms } from "./roomGate.ts";
import type { Room } from "./roomTypes.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";

const room = (id: string, extra: Partial<Room> = {}): Room =>
	({ id, ...roomKeys(id), harnesses: [], ...extra }) as Room;

describe("gatedRooms", () => {
	it("splits open rooms by the daemon's gate", () => {
		const g = gatedRooms([
			room("a"),
			room("b", { gate: "missingFolder" }),
			room("c", { gate: "repoMismatch" }),
		]);
		expect([...g.missing]).toEqual([roomKey(TEST_DAEMON, "b")]);
		expect([...g.mismatched]).toEqual([roomKey(TEST_DAEMON, "c")]);
	});

	it("ignores a gate on an archived room", () => {
		const g = gatedRooms([room("a", { gate: "repoMismatch", archived: 1 })]);
		expect(g.missing.size + g.mismatched.size).toBe(0);
	});
});

describe("gatedRooms with two daemons (#986)", () => {
	it("returns keys, so the same id on two daemons stays apart", () => {
		const other = asDaemonId("d-b");
		const g = gatedRooms([
			room("a", { gate: "missingFolder" }),
			{ ...room("a"), ...roomKeys("a", other), gate: "repoMismatch" },
		]);
		expect([...g.missing]).toEqual([roomKey(TEST_DAEMON, "a")]);
		expect([...g.mismatched]).toEqual([roomKey(other, "a")]);
	});
});

describe("confirmRefusalNotice", () => {
	it("words the two refusals the user can act on", () => {
		expect(confirmRefusalNotice("not_storable")).toContain("not a usable repository");
		expect(confirmRefusalNotice(new Error("folder_missing"))).toContain("missing");
	});

	it("has no wording for anything else", () => {
		expect(confirmRefusalNotice("unknown_room")).toBeNull();
	});
});
