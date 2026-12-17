import { describe, expect, it } from "vitest";
import { harnessKey, roomKey } from "../daemonKeys.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "../testDaemon.ts";
import type { Room } from "../types.ts";
import { activeTodoTarget, todoAddMessage } from "./addFeedback.ts";

describe("todoAddMessage", () => {
	it("words added vs duplicate per scope", () => {
		expect(todoAddMessage("room", true)).toBe("Added to room todos");
		expect(todoAddMessage("global", true)).toBe("Added to global todos");
		expect(todoAddMessage("room", false)).toBe("Already in room todos");
	});
});

describe("activeTodoTarget", () => {
	const room = (harnesses: { id: string }[], activeHarnessId: string) =>
		({
			id: "r1",
			...roomKeys("r1"),
			harnesses: harnesses.map((h) => ({ ...h, ...harnessKeys(h.id) })),
			activeHarnessId,
		}) as unknown as Room;
	const key = roomKey(TEST_DAEMON, "r1");
	it("targets the active harness, or the room alone without one", () => {
		expect(activeTodoTarget([room([{ id: "h1" }], "h1")], key)).toEqual({
			room: key,
			harness: harnessKey(TEST_DAEMON, "h1"),
		});
		expect(activeTodoTarget([room([], "")], key)).toEqual({ room: key });
		expect(activeTodoTarget([], key)).toBeNull();
	});
});
