import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import type { PendingSettled } from "./pendingRooms.ts";
import {
	dismissed,
	onScreenRoom,
	roomSwitched,
	settled,
	started,
	type ViewedPending,
	viewRequested,
} from "./pendingView.ts";

const event = (id: string, outcome: PendingSettled["outcome"]): PendingSettled => ({
	id,
	outcome,
	room: {
		id,
		daemon: "d-local" as DaemonId,
		name: "task",
		branch: "feat/task",
		baseBranch: "main",
		worktreePath: "/wt/task",
		repoRoot: "/repo",
		state: outcome === "failed" ? "failed" : "creating",
		step: "room",
	},
});

describe("pendingView", () => {
	it("shows the placeholder the user just started or asked for", () => {
		expect(started("p1")).toBe("p1");
		expect(viewRequested("p2")).toBe("p2");
	});

	it("shows none once a real room is picked", () => {
		expect(roomSwitched()).toBeNull();
	});

	it.each<
		[string, ViewedPending, boolean, PendingSettled["outcome"], ViewedPending, boolean, boolean]
	>([
		["created while viewed: takes focus", "p1", false, "created", null, true, false],
		["created while another is viewed", "p2", false, "created", "p2", false, true],
		["created while the user is on a room", null, false, "created", null, false, true],
		["created under the Control Center", "p1", true, "created", null, false, true],
		["failed while viewed stays", "p1", false, "failed", "p1", false, false],
		["failed while another is viewed", "p2", false, "failed", "p2", false, true],
		["failed while the user is on a room", null, false, "failed", null, false, true],
		["failed under the Control Center", "p1", true, "failed", "p1", false, true],
	])("%s", (_name, viewed, covered, outcome, after, activate, notify) => {
		expect(settled(viewed, event("p1", outcome), covered)).toEqual({
			viewed: after,
			activate,
			notify,
		});
	});

	it("puts no room on screen while a placeholder covers the workspace", () => {
		expect(onScreenRoom("d/r" as never, false)).toBe("d/r");
		expect(onScreenRoom("d/r" as never, true)).toBe("");
	});

	it.each<[ViewedPending, ViewedPending]>([
		["p1", null],
		["p2", "p2"],
		[null, null],
	])("dismissing p1 while viewing %s leaves %s", (viewed, after) => {
		expect(dismissed(viewed, "p1")).toBe(after);
	});
});
