import { describe, expect, it } from "vitest";
import { confirmRefusalNotice, gatedRooms } from "./roomGate.ts";
import type { Room } from "./roomTypes.ts";

const room = (id: string, extra: Partial<Room> = {}): Room =>
	({ id, harnesses: [], ...extra }) as Room;

describe("gatedRooms", () => {
	it("splits open rooms by the daemon's gate", () => {
		const g = gatedRooms([
			room("a"),
			room("b", { gate: "missingFolder" }),
			room("c", { gate: "repoMismatch" }),
		]);
		expect([...g.missing]).toEqual(["b"]);
		expect([...g.mismatched]).toEqual(["c"]);
	});

	it("ignores a gate on an archived room", () => {
		const g = gatedRooms([room("a", { gate: "repoMismatch", archived: 1 })]);
		expect(g.missing.size + g.mismatched.size).toBe(0);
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
