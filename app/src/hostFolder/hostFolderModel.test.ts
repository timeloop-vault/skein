import { describe, expect, it } from "vitest";
import {
	currentFolder,
	initialState,
	type PickerAction,
	type PickerState,
	pickerReducer,
	upTarget,
} from "./hostFolderModel";

const run = (s: PickerState, ...actions: PickerAction[]): PickerState =>
	actions.reduce(pickerReducer, s);

const loaded = (initialPath?: string, root: string | null = "/ws"): PickerState =>
	run(initialState(initialPath), {
		type: "listLoaded",
		root,
		entries: [{ path: "/ws/a", name: "a", headBranch: "main" }],
		truncated: false,
	});

describe("hostFolderModel", () => {
	it("starts on the workspace list, loading", () => {
		const s = initialState();
		expect(s.view).toBe("workspaces");
		expect(s.list.status).toBe("loading");
	});

	it("stores the loaded list with its truncated flag", () => {
		const s = run(initialState(), {
			type: "listLoaded",
			root: "/ws",
			entries: [],
			truncated: true,
		});
		expect(s.list).toMatchObject({ status: "loaded", root: "/ws", truncated: true });
	});

	it("records a refused list", () => {
		const s = run(initialState(), { type: "listRefused", message: "boom" });
		expect(s.list).toEqual({ status: "refused", message: "boom" });
	});

	it("browse starts at the root", () => {
		const s = run(loaded(), { type: "showBrowse" });
		expect(s.view).toBe("browse");
		expect(s.browse).toEqual({ status: "loading", path: "/ws" });
	});

	it("browse starts at initialPath when under the root", () => {
		const s = run(loaded("/ws/a/b"), { type: "showBrowse" });
		expect(currentFolder(s)).toBe("/ws/a/b");
	});

	it("initialPath outside the root falls back to the root", () => {
		const s = run(loaded("/elsewhere/x"), { type: "showBrowse" });
		expect(currentFolder(s)).toBe("/ws");
	});

	it("ignores path case on a Windows host", () => {
		const s = run(
			initialState("c:\\Work\\Repo"),
			{ type: "listLoaded", root: "C:\\work", entries: [], truncated: false, os: "windows" },
			{ type: "showBrowse" },
		);
		expect(currentFolder(s)).toBe("c:\\Work\\Repo");
		expect(upTarget(s)).toBe("c:\\Work");
	});

	it("browses a verbatim path under a Windows root and goes up to the root", () => {
		let s = run(
			initialState("\\\\?\\C:\\work\\aux\\sub"),
			{ type: "listLoaded", root: "C:\\work", entries: [], truncated: false, os: "windows" },
			{ type: "showBrowse" },
		);
		expect(currentFolder(s)).toBe("\\\\?\\C:\\work\\aux\\sub");
		s = run(s, { type: "up" });
		expect(currentFolder(s)).toBe("\\\\?\\C:\\work\\aux");
		s = run(s, { type: "up" });
		expect(currentFolder(s)).toBe("C:\\work");
		expect(upTarget(s)).toBeNull();
	});

	it("keeps path case on a Linux host", () => {
		const s = run(
			initialState("/Work/a"),
			{ type: "listLoaded", root: "/work", entries: [], truncated: false, os: "linux" },
			{ type: "showBrowse" },
		);
		expect(currentFolder(s)).toBe("/work");
	});

	it("showBrowse does nothing without a root", () => {
		const s = run(loaded(undefined, null), { type: "showBrowse" });
		expect(s.view).toBe("workspaces");
		expect(s.browse.status).toBe("idle");
	});

	it("enters a sub-folder and goes up to the root and no further", () => {
		let s = run(
			loaded(),
			{ type: "showBrowse" },
			{ type: "browseLoaded", path: "/ws", entries: [{ name: "a", path: "/ws/a" }] },
			{ type: "enter", path: "/ws/a" },
		);
		expect(currentFolder(s)).toBe("/ws/a");
		expect(upTarget(s)).toBe("/ws");
		s = run(s, { type: "up" });
		expect(currentFolder(s)).toBe("/ws");
		expect(upTarget(s)).toBeNull();
		s = run(s, { type: "up" });
		expect(currentFolder(s)).toBe("/ws");
	});

	it("enter from the workspace list opens that folder in browse", () => {
		const s = run(loaded(), { type: "enter", path: "/ws/a" });
		expect(s.view).toBe("browse");
		expect(currentFolder(s)).toBe("/ws/a");
	});

	it("discards a late answer for a folder the user left", () => {
		const s = run(
			loaded(),
			{ type: "showBrowse" },
			{ type: "enter", path: "/ws/a" },
			{ type: "browseLoaded", path: "/ws", entries: [{ name: "stale", path: "/ws/stale" }] },
			{ type: "browseRefused", path: "/ws", message: "late" },
		);
		expect(s.browse).toEqual({ status: "loading", path: "/ws/a" });
	});

	it("applies the answer for the current folder", () => {
		const s = run(
			loaded(),
			{ type: "showBrowse" },
			{ type: "browseLoaded", path: "/ws", entries: [{ name: "a", path: "/ws/a" }] },
		);
		expect(s.browse).toMatchObject({ status: "loaded", path: "/ws" });
	});

	it("records a refusal for the current folder and keeps the path", () => {
		const s = run(
			loaded(),
			{ type: "showBrowse" },
			{ type: "browseRefused", path: "/ws", message: "no" },
		);
		expect(s.browse).toEqual({ status: "refused", path: "/ws", message: "no" });
		expect(currentFolder(s)).toBe("/ws");
	});

	it("keeps the browse position when switching views back and forth", () => {
		const s = run(
			loaded(),
			{ type: "showBrowse" },
			{ type: "enter", path: "/ws/a" },
			{ type: "showWorkspaces" },
			{ type: "showBrowse" },
		);
		expect(currentFolder(s)).toBe("/ws/a");
	});
});
