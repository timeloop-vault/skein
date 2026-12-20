import { describe, expect, it } from "vitest";
import { isUnderRoot, worktreeOutsideRootMessage } from "./hostPaths.ts";

describe("isUnderRoot", () => {
	it("accepts the root itself and anything below", () => {
		expect(isUnderRoot("/work", "/work")).toBe(true);
		expect(isUnderRoot("/work", "/work/app")).toBe(true);
		expect(isUnderRoot("/work", "/work/app/src")).toBe(true);
	});

	it("rejects a sibling sharing a prefix", () => {
		expect(isUnderRoot("/work", "/workshop")).toBe(false);
		expect(isUnderRoot("/work", "/workshop/app")).toBe(false);
	});

	it("rejects outside paths and the parent", () => {
		expect(isUnderRoot("/work/app", "/work")).toBe(false);
		expect(isUnderRoot("/work", "/other")).toBe(false);
	});

	it("ignores trailing separators", () => {
		expect(isUnderRoot("/work/", "/work")).toBe(true);
		expect(isUnderRoot("/work", "/work/app/")).toBe(true);
		expect(isUnderRoot("/work//", "/work/x//")).toBe(true);
	});

	it("handles Windows paths and mixed separators", () => {
		expect(isUnderRoot("C:\\work", "C:\\work\\app")).toBe(true);
		expect(isUnderRoot("C:\\work\\", "C:\\work")).toBe(true);
		expect(isUnderRoot("C:\\work", "C:\\workshop")).toBe(false);
		expect(isUnderRoot("C:/work", "C:\\work\\app")).toBe(true);
	});

	it("is case-sensitive", () => {
		expect(isUnderRoot("/work", "/Work/app")).toBe(false);
		expect(isUnderRoot("C:\\work", "c:\\work\\app")).toBe(false);
	});

	it("handles a filesystem root", () => {
		expect(isUnderRoot("/", "/anything")).toBe(true);
		expect(isUnderRoot("/", "/")).toBe(true);
	});
});

describe("worktreeOutsideRootMessage", () => {
	it("names the root in plain words", () => {
		expect(worktreeOutsideRootMessage("/work")).toBe(
			"The worktree folder would fall outside this host's workspace root (/work). Use the current branch instead.",
		);
	});
});
