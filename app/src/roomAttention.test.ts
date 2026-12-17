import { describe, expect, it } from "vitest";
import { roomKey } from "./daemonKeys.ts";
import { attentionClearPatch } from "./roomAttention.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

function room(id: string, opts: Partial<Room> = {}): Room {
	return {
		id,
		...roomKeys(id),
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...opts,
	};
}

const R = (id: string) => roomKey(TEST_DAEMON, id);

describe("attentionClearPatch", () => {
	it("patches attention to null on the active room", () => {
		const rooms = [room("a", { attention: true }), room("b")];
		expect(attentionClearPatch(rooms, R("a"))).toEqual({
			room: R("a"),
			fields: { attention: null },
		});
	});

	it("only targets the active room", () => {
		const rooms = [room("a", { attention: true }), room("b", { attention: true })];
		expect(attentionClearPatch(rooms, R("b"))?.room).toBe(R("b"));
	});

	it("sends nothing when activeId is null", () => {
		expect(attentionClearPatch([room("a", { attention: true })], null)).toBeNull();
	});

	it("sends nothing when the active room is not found", () => {
		expect(attentionClearPatch([room("a", { attention: true })], R("missing"))).toBeNull();
	});

	it("sends nothing when the active room has no mark", () => {
		expect(attentionClearPatch([room("a"), room("b", { attention: true })], R("a"))).toBeNull();
	});
});
