import { describe, expect, it } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import {
	pendingCardText,
	pendingNoticeBody,
	pendingTabTitle,
	shownPending,
} from "./pendingCardText.ts";
import type { PendingRoom } from "./pendingRooms.ts";

const base: PendingRoom = {
	id: "p1",
	daemon: asDaemonId("d-local"),
	name: "fix login",
	branch: "fix-login",
	baseBranch: "main",
	worktreePath: "/w/fix-login",
	repoRoot: "/w/repo",
	state: "creating",
	step: "worktree",
};

describe("pendingCardText", () => {
	const branch = "Branch fix-login from main";
	const folder = "Folder /w/fix-login";
	const kept = "The worktree at /w/fix-login is kept. Dismiss leaves it on disk.";
	const working = "You can keep working in other rooms. This room opens when it is ready.";

	it.each([
		["creating", "worktree", "Creating worktree…", [branch, folder], working, false],
		["creating", "room", "Worktree created. Starting the room…", [], working, false],
		[
			"failed",
			"worktree",
			"Could not create the worktree",
			[branch, folder],
			"Nothing was created.",
			true,
		],
		[
			"failed",
			"room",
			"The worktree was created, but the room could not be opened",
			[branch, folder],
			kept,
			true,
		],
	] as const)("%s at the %s step", (state, step, status, lines, note, canRetry) => {
		const room = { ...base, state, step };
		const expected = { heading: "fix login", status, lines, note, canRetry };
		expect(pendingCardText(room, null)).toEqual(expected);
		const hostLine = lines.length > 0 ? ["Host box"] : [];
		expect(pendingCardText(room, "box")).toEqual({ ...expected, lines: [...lines, ...hostLine] });
	});
});

describe("pendingNoticeBody", () => {
	it.each([
		["creating", "room", undefined, "Room is ready"],
		["failed", "worktree", "disk full", "Could not create the worktree: disk full"],
		["failed", "room", "link lost", "Could not open the room: link lost"],
		["failed", "room", "", "Could not open the room"],
	] as const)("%s at the %s step: %s", (state, step, error, body) => {
		const room = { ...base, state, step, ...(error === undefined ? {} : { error }) };
		expect(pendingNoticeBody(room)).toBe(body);
	});
});

describe("pendingTabTitle", () => {
	it.each([
		["creating", "worktree", "Creating worktree…"],
		["creating", "room", "Creating room…"],
		["failed", "worktree", "Worktree creation failed"],
		["failed", "room", "Room creation failed"],
	] as const)("%s at the %s step", (state, step, title) => {
		expect(pendingTabTitle({ ...base, state, step })).toBe(title);
	});
});

describe("shownPending", () => {
	const other = { ...base, id: "p2" };

	it("shows the viewed one, and nothing for an id that is gone", () => {
		expect(shownPending([base, other], "p2", true)).toBe(other);
		expect(shownPending([base], "gone", true)).toBeNull();
		expect(shownPending([base], null, true)).toBeNull();
	});

	it("stands in the first one when there are no rooms", () => {
		expect(shownPending([base, other], null, false)).toBe(base);
		expect(shownPending([base, other], "p2", false)).toBe(other);
		expect(shownPending([], null, false)).toBeNull();
	});
});
