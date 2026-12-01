import { beforeEach, describe, expect, it } from "vitest";
import { isNewProcess, resetProcessFreshness } from "./processFreshness.ts";

beforeEach(resetProcessFreshness);

describe("isNewProcess", () => {
	it("is true for a daemon-spawned process that reports started: false (#851)", () => {
		expect(isNewProcess("h", { started: false, spawnedAtMs: 100 })).toBe(true);
	});
	it("is false for a second ensure of the same process", () => {
		isNewProcess("h", { started: false, spawnedAtMs: 100 });
		expect(isNewProcess("h", { started: false, spawnedAtMs: 100 })).toBe(false);
		expect(isNewProcess("h", { started: true, spawnedAtMs: 100 })).toBe(false);
	});
	it("is true again after a restart gives a newer spawn time", () => {
		isNewProcess("h", { started: false, spawnedAtMs: 100 });
		expect(isNewProcess("h", { started: false, spawnedAtMs: 200 })).toBe(true);
	});
	it("tracks harnesses separately", () => {
		isNewProcess("a", { started: false, spawnedAtMs: 100 });
		expect(isNewProcess("b", { started: false, spawnedAtMs: 100 })).toBe(true);
	});
	it("falls back to started without spawnedAtMs", () => {
		expect(isNewProcess("h", { started: true })).toBe(true);
		expect(isNewProcess("h", { started: false })).toBe(false);
		expect(isNewProcess("h", { started: true, spawnedAtMs: null })).toBe(true);
	});
});
