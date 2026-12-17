import { describe, expect, it } from "vitest";
import { parseFocus, parseTodoRef } from "./popoutPayloads.ts";

describe("parseFocus", () => {
	it("accepts a room key, with or without a harness key", () => {
		expect(parseFocus({ roomKey: "d1/r" })).toEqual({ room: "d1/r" });
		expect(parseFocus({ roomKey: "d1/r", harnessKey: "d1/h" })).toEqual({
			room: "d1/r",
			harness: "d1/h",
		});
	});

	it("ignores a message whose key does not parse", () => {
		expect(parseFocus({ roomKey: "bare" })).toBeNull();
		expect(parseFocus({ roomKey: "d1/" })).toBeNull();
		expect(parseFocus({ roomKey: "d1/r", harnessKey: "bare" })).toBeNull();
		expect(parseFocus({ roomKey: 5 })).toBeNull();
		expect(parseFocus({ roomId: "r" })).toBeNull();
		expect(parseFocus(null)).toBeNull();
	});
});

describe("parseTodoRef", () => {
	it("accepts a global ref without a room and a room ref with a key", () => {
		expect(parseTodoRef({ scope: "global", id: "t" })).toMatchObject({ scope: "global", id: "t" });
		expect(parseTodoRef({ scope: "room", id: "t", roomKey: "d2/r" })).toMatchObject({
			room: "d2/r",
		});
	});

	it("ignores an unparseable key or a malformed ref", () => {
		expect(parseTodoRef({ scope: "room", id: "t", roomKey: "r" })).toBeNull();
		expect(parseTodoRef({ scope: "room", id: "t", roomKey: 1 })).toBeNull();
		expect(parseTodoRef({ scope: "other", id: "t" })).toBeNull();
		expect(parseTodoRef({ scope: "room" })).toBeNull();
		expect(parseTodoRef("x")).toBeNull();
	});
});
