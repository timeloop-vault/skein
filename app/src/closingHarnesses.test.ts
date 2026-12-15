import { afterEach, describe, expect, it } from "vitest";
import {
	clearClosing,
	dropClosingMutations,
	isClosing,
	markClosing,
	pruneClosing,
	unmarkClosing,
} from "./closingHarnesses.ts";
import type { RoomMutation } from "./roomMutations.ts";
import type { Harness, Room } from "./types.ts";

const h = (id: string) => ({ id, kind: "shell", name: id }) as unknown as Harness;

afterEach(clearClosing);

describe("closingHarnesses (#758)", () => {
	it("marks, unmarks and prunes", () => {
		markClosing("a");
		markClosing("b");
		expect(isClosing("a")).toBe(true);
		unmarkClosing("a");
		expect(isClosing("a")).toBe(false);
		pruneClosing(new Set(["x"]));
		expect(isClosing("b")).toBe(false);
		markClosing("c");
		pruneClosing(new Set(["c"]));
		expect(isClosing("c")).toBe(true);
	});

	it("drops harness mutations for closing ids and keeps the rest", () => {
		markClosing("b");
		const room = { id: "r" } as unknown as Room;
		const ms: RoomMutation[] = [
			{ type: "updateRoom", room },
			{ type: "putHarness", roomId: "r", harness: h("a") },
			{ type: "putHarness", roomId: "r", harness: h("b") },
			{ type: "removeHarness", roomId: "r", harnessId: "b" },
			{ type: "reorderHarnesses", roomId: "r", harnessIds: ["b", "a"] },
			{ type: "reorderHarnesses", roomId: "r", harnessIds: ["b"] },
		];
		expect(dropClosingMutations(ms)).toEqual([
			{ type: "updateRoom", room },
			{ type: "putHarness", roomId: "r", harness: h("a") },
			{ type: "reorderHarnesses", roomId: "r", harnessIds: ["a"] },
		]);
	});

	it("returns the same list when nothing is closing", () => {
		const ms: RoomMutation[] = [{ type: "removeRoom", roomId: "r" }];
		expect(dropClosingMutations(ms)).toBe(ms);
	});
});
