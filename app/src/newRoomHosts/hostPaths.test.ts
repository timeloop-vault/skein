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

	it("ignores case for a Windows daemon", () => {
		expect(isUnderRoot("C:\\work", "c:\\Work\\Repo", "windows")).toBe(true);
		expect(isUnderRoot("C:\\work", "c:/Work/Repo", "windows")).toBe(true);
		expect(isUnderRoot("C:\\work", "C:\\workspace2", "windows")).toBe(false);
		expect(isUnderRoot("C:\\work", "c:\\WorkSpace2", "windows")).toBe(false);
	});

	it("is case-sensitive for other daemons", () => {
		expect(isUnderRoot("/work", "/Work/a", "linux")).toBe(false);
		expect(isUnderRoot("/work", "/Work/a", "macos")).toBe(false);
		expect(isUnderRoot("C:\\work", "c:\\work\\app", "other")).toBe(false);
	});

	it("goes by the root's shape when the daemon did not say", () => {
		expect(isUnderRoot("C:\\work", "c:\\Work\\Repo")).toBe(true);
		expect(isUnderRoot("C:/work", "c:/Work/a")).toBe(true);
		expect(isUnderRoot("\\\\srv\\share", "\\\\SRV\\Share\\a")).toBe(true);
		expect(isUnderRoot("/work", "/Work/app")).toBe(false);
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

	it("reads a verbatim Windows path as the plain one", () => {
		expect(isUnderRoot("C:\\work", "\\\\?\\C:\\work\\aux", "windows")).toBe(true);
		expect(isUnderRoot("C:\\work", "\\\\?\\C:\\work\\aux\\sub", "windows")).toBe(true);
		expect(isUnderRoot("C:\\work", "\\\\?\\c:\\Work\\aux")).toBe(true);
		expect(isUnderRoot("\\\\?\\C:\\work", "C:\\work\\a")).toBe(true);
		expect(isUnderRoot("C:\\work", "\\\\?\\C:\\workspace2\\x", "windows")).toBe(false);
		expect(isUnderRoot("\\\\srv\\share", "\\\\?\\UNC\\srv\\share\\aux")).toBe(true);
		expect(isUnderRoot("\\\\srv\\share", "\\\\?\\unc\\SRV\\share\\aux", "windows")).toBe(true);
		expect(isUnderRoot("\\\\srv\\share", "\\\\?\\UNC\\srv\\other\\aux")).toBe(false);
	});

	it("leaves the prefix alone on a host that is not Windows", () => {
		expect(isUnderRoot("/work", "\\\\?\\/work/a")).toBe(false);
		expect(isUnderRoot("/work", "/work/\\\\?\\a", "linux")).toBe(true);
		expect(isUnderRoot("C:\\work", "\\\\?\\C:\\work\\a", "linux")).toBe(false);
	});
});
