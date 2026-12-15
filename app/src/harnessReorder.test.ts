import { describe, expect, it } from "vitest";
import { reorderedHarnessIds } from "./harnessReorder.ts";

const hs = ["a", "b", "c", "d"].map((id) => ({ id }));

describe("reorderedHarnessIds", () => {
	it("moves forwards, before and after", () => {
		expect(reorderedHarnessIds(hs, "a", "c", "before")).toEqual(["b", "a", "c", "d"]);
		expect(reorderedHarnessIds(hs, "a", "c", "after")).toEqual(["b", "c", "a", "d"]);
		expect(reorderedHarnessIds(hs, "a", "d", "after")).toEqual(["b", "c", "d", "a"]);
	});

	it("moves backwards, before and after", () => {
		expect(reorderedHarnessIds(hs, "d", "b", "before")).toEqual(["a", "d", "b", "c"]);
		expect(reorderedHarnessIds(hs, "d", "b", "after")).toEqual(["a", "b", "d", "c"]);
		expect(reorderedHarnessIds(hs, "c", "a", "before")).toEqual(["c", "a", "b", "d"]);
	});

	it("returns null when nothing changes", () => {
		expect(reorderedHarnessIds(hs, "b", "b", "before")).toBeNull();
		expect(reorderedHarnessIds(hs, "x", "b", "before")).toBeNull();
		expect(reorderedHarnessIds(hs, "b", "x", "after")).toBeNull();
		expect(reorderedHarnessIds(hs, "b", "c", "before")).toBeNull();
		expect(reorderedHarnessIds(hs, "b", "a", "after")).toBeNull();
	});

	it("does not mutate its input", () => {
		reorderedHarnessIds(hs, "a", "d", "after");
		expect(hs.map((h) => h.id)).toEqual(["a", "b", "c", "d"]);
	});
});
