import { describe, expect, it } from "vitest";
import type { DaemonId } from "./daemonKeys.ts";
import { isPathScopeRefusal, settledFolderFor } from "./folderInspectRules.ts";

const a = "a" as DaemonId;
const b = "b" as DaemonId;

describe("settledFolderFor", () => {
	it("returns the folder for the target it settled on", () => {
		expect(settledFolderFor({ target: a, folder: "/x" }, a)).toBe("/x");
		expect(settledFolderFor({ target: null, folder: "/x" }, null)).toBe("/x");
	});
	it("is empty after a target switch", () => {
		expect(settledFolderFor({ target: a, folder: "/x" }, b)).toBe("");
		expect(settledFolderFor({ target: null, folder: "/x" }, a)).toBe("");
	});
});

describe("isPathScopeRefusal", () => {
	it("flags the three scope codes", () => {
		for (const c of ["outside_remote_scope", "no_workspace_root", "outside_workspace_root"]) {
			expect(isPathScopeRefusal(`git: ${c}`)).toBe(true);
		}
	});
	it("leaves other errors alone", () => {
		expect(isPathScopeRefusal("git: permission denied")).toBe(false);
	});
});
