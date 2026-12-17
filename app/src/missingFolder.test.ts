import { describe, expect, it } from "vitest";
import { recoveryOptions, sessionsToClearOnRepoint } from "./missingFolder.ts";
import { harnessKeys, roomKeys } from "./testDaemon.ts";
import type { Harness, Room } from "./types.ts";

const room = (over: Partial<Room> = {}): Room => ({
	id: "r1",
	...roomKeys("r1"),
	name: "room",
	task: "task",
	status: "idle",
	badge: 0,
	harnesses: [],
	activeHarnessId: "",
	cwd: "/repo-wt/room",
	...over,
});

const harness = (over: Partial<Harness> = {}): Harness => ({
	id: "h1",
	...harnessKeys("h1"),
	kind: "claude",
	name: "CC-1",
	status: "idle",
	model: "sonnet-4.5",
	tokens: "0",
	...over,
});

describe("recoveryOptions", () => {
	it("offers recreate when the room is a worktree whose branch is still in the repo", () => {
		const r = room({ branch: "feature-x", repoRoot: "/repo" });
		const info = { exists: true, isRepo: true, branches: [{ name: "feature-x" }] };
		expect(recoveryOptions(r, info)).toEqual({ canRecreateWorktree: true });
	});

	it("refuses with a reason when there is no branch on record", () => {
		const r = room({ repoRoot: "/repo" });
		expect(recoveryOptions(r, undefined)).toEqual({
			canRecreateWorktree: false,
			reason: "This room has no branch on record.",
		});
	});

	it("refuses with a reason when there is no repoRoot on record", () => {
		const r = room({ branch: "feature-x" });
		expect(recoveryOptions(r, undefined)).toEqual({
			canRecreateWorktree: false,
			reason: "This room's repository isn't known.",
		});
	});

	it("refuses when the room's cwd IS the repoRoot (main checkout, not a worktree)", () => {
		const r = room({ branch: "main", repoRoot: "/repo-wt/room" });
		expect(recoveryOptions(r, undefined)).toEqual({
			canRecreateWorktree: false,
			reason: "This room is the main checkout, not a worktree.",
		});
	});

	it("refuses while the repoRoot hasn't been checked yet", () => {
		const r = room({ branch: "feature-x", repoRoot: "/repo" });
		expect(recoveryOptions(r, undefined).canRecreateWorktree).toBe(false);
	});

	it("refuses when the repoRoot is also missing", () => {
		const r = room({ branch: "feature-x", repoRoot: "/repo" });
		const info = { exists: false, isRepo: false, branches: [] };
		expect(recoveryOptions(r, info)).toEqual({
			canRecreateWorktree: false,
			reason: "The repository at /repo is also missing.",
		});
	});

	it("refuses when the repoRoot is no longer a git repository", () => {
		const r = room({ branch: "feature-x", repoRoot: "/repo" });
		const info = { exists: true, isRepo: false, branches: [] };
		expect(recoveryOptions(r, info)).toEqual({
			canRecreateWorktree: false,
			reason: "/repo is no longer a git repository.",
		});
	});

	it("refuses when the branch no longer exists in the repo", () => {
		const r = room({ branch: "feature-x", repoRoot: "/repo" });
		const info = { exists: true, isRepo: true, branches: [{ name: "main" }] };
		expect(recoveryOptions(r, info)).toEqual({
			canRecreateWorktree: false,
			reason: 'Branch "feature-x" no longer exists in the repository.',
		});
	});
});

describe("sessionsToClearOnRepoint (#755, #758)", () => {
	it("lists the moved harnesses that have a cmd and can resume", () => {
		const r = room({
			cwd: "/old",
			harnesses: [
				harness({
					id: "c",
					kind: "claude",
					cwd: "/old",
					cmd: ["claude"],
					sessionId: "s1",
					launch: { mode: "shell", argv: ["bash"] },
				}),
				harness({ id: "o", kind: "opencode", cwd: "/old", cmd: ["opencode"], sessionId: "s2" }),
				harness({ id: "sh", kind: "byoh", cwd: "/old", cmd: ["bash"], sessionId: "s3" }),
				harness({ id: "f", kind: "files", cwd: "/old", sessionId: "s4" }),
				harness({ id: "nocmd", kind: "claude", cwd: "/old" }),
				harness({ id: "nocwd", kind: "claude", cmd: ["claude"] }),
				harness({ id: "away", kind: "claude", cwd: "/elsewhere", cmd: ["claude"] }),
			],
		});
		expect(sessionsToClearOnRepoint(r)).toEqual(["c", "o"]);
	});

	it("is empty for a room with no harnesses", () => {
		expect(sessionsToClearOnRepoint(room())).toEqual([]);
	});
});
