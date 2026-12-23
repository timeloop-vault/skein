import { describe, expect, it } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import { pendingCardText, pendingNoticeBody, pendingTabTitle } from "./pendingCardText.ts";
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
			"Retry is safe: it checks whether the worktree already exists.",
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
