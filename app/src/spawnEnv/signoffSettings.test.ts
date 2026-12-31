import { describe, expect, it } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import type { ProjectSettings } from "../types.ts";
import {
	signoffDefault,
	signoffProjectKeys,
	signoffProjects,
	signoffSupported,
	withProjectSignoff,
} from "./signoffSettings.ts";

const here = asDaemonId("11111111-1111-4111-8111-111111111111");
const there = asDaemonId("22222222-2222-4222-8222-222222222222");

const repo = (...rootCommits: string[]) => ({ repoIdentity: { rootCommits } });

describe("signoff settings", () => {
	it("reads missing keys as required with no overrides", () => {
		expect(signoffDefault({})).toBe(true);
		expect(signoffDefault({ signoffRequired: false })).toBe(false);
		expect(signoffProjects([], here, undefined)).toEqual([]);
	});

	it("keys a room by its root commits, else by its path", () => {
		expect(signoffProjectKeys({ ...repo("aaa", "bbb"), repoRoot: "/repo" })).toEqual([
			"root:aaa",
			"root:bbb",
		]);
		expect(signoffProjectKeys({ repoRoot: "/repo", cwd: "/wt" })).toEqual(["path:/repo"]);
		expect(signoffProjectKeys({ ...repo(), cwd: "/plain" })).toEqual(["path:/plain"]);
		expect(signoffProjectKeys({})).toEqual([]);
	});

	it("merges clones, worktrees and forks into one row", () => {
		const rows = signoffProjects(
			[
				{ daemon: here, ...repo("aaa"), repoRoot: "/src/app", cwd: "/wt/one" },
				{ daemon: here, ...repo("bbb"), repoRoot: "/src/fork" },
				{ daemon: here, ...repo("aaa", "bbb"), repoRoot: "/src/clone" },
				{ daemon: here, ...repo("aaa"), repoRoot: "/src/app", cwd: "/wt/two" },
			],
			here,
			undefined,
		);
		expect(rows).toEqual([
			{
				keys: ["root:aaa", "root:bbb"],
				name: "app",
				paths: ["/src/app", "/src/clone", "/src/fork"],
				pathKeys: ["path:/src/app", "path:/src/clone", "path:/src/fork"],
				storeName: "app",
				choice: "default",
				stale: false,
			},
		]);
	});

	it("lists only the selected daemon's rooms, cwd-only ones included", () => {
		const rows = signoffProjects(
			[
				{ daemon: here, cwd: "C:\\work\\Beta\\" },
				{ daemon: here },
				{ daemon: there, repoRoot: "/src/elsewhere" },
			],
			here,
			undefined,
		);
		expect(rows.map((r) => [r.name, r.keys])).toEqual([["Beta", ["path:C:\\work\\Beta\\"]]]);
	});

	it("reads any root's value, and on when they disagree", () => {
		const rooms = [{ daemon: here, ...repo("aaa", "bbb"), repoRoot: "/src/app" }];
		const choice = (projects: Record<string, ProjectSettings>) =>
			signoffProjects(rooms, here, projects)[0]?.choice;
		expect(choice({ "root:bbb": { signoffRequired: false } })).toBe("off");
		expect(
			choice({ "root:aaa": { signoffRequired: false }, "root:bbb": { signoffRequired: true } }),
		).toBe("on");
	});

	it("writes and clears every root key", () => {
		const row = { keys: ["root:aaa", "root:bbb"], storeName: "app" };
		const set = withProjectSignoff({ "path:/x": { signoffRequired: true } }, row, "off");
		expect(set).toEqual({
			"path:/x": { signoffRequired: true },
			"root:aaa": { signoffRequired: false, name: "app" },
			"root:bbb": { signoffRequired: false, name: "app" },
		});
		expect(withProjectSignoff(set, row, "default")).toEqual({
			"path:/x": { signoffRequired: true },
		});
		expect(set["root:aaa"]?.signoffRequired).toBe(false);
	});

	it("keeps an entry's other keys, and a stored name when none is given", () => {
		const projects = {
			"root:aaa": { signoffRequired: false, name: "old", other: 1 } as ProjectSettings,
		};
		const row = { keys: ["root:aaa"] };
		expect(withProjectSignoff(projects, row, "on")).toEqual({
			"root:aaa": { signoffRequired: true, name: "old", other: 1 },
		});
		expect(withProjectSignoff(projects, row, "default")).toEqual({
			"root:aaa": { name: "old", other: 1 },
		});
	});

	it("shows leftovers by stored name, else short sha or path", () => {
		const rows = signoffProjects([], here, {
			"root:0123456789abcdef": { signoffRequired: true },
			"root:fedcba9876543210": { signoffRequired: false, name: "zeta" },
			"path:/gone/alpha": { signoffRequired: false },
			"root:only-a-name": { name: "ignored" },
		});
		expect(rows.map((r) => [r.name, r.paths, r.choice, r.stale, r.storeName])).toEqual([
			["alpha", ["/gone/alpha"], "off", true, undefined],
			["commit 0123456", ["commit 0123456"], "on", true, undefined],
			["zeta", ["commit fedcba9"], "off", true, undefined],
		]);
	});

	it("is supported only when the daemon sends the default", () => {
		expect(signoffSupported({})).toBe(false);
		expect(signoffSupported({ signoffRequired: false })).toBe(true);
		expect(signoffSupported({ signoffRequired: true })).toBe(true);
	});

	const identified = [{ daemon: here, ...repo("aaa"), repoRoot: "/src/app", cwd: "/wt" }];
	const listed = (projects: Record<string, ProjectSettings>) =>
		signoffProjects(identified, here, projects).map((r) => [r.choice, r.stale, r.keys]);

	it("keeps an on stored by path, in the project's row", () => {
		expect(listed({ "path:/src/app": { signoffRequired: true } })).toEqual([
			["on", false, ["root:aaa"]],
		]);
		expect(
			listed({
				"path:/src/app": { signoffRequired: true },
				"root:aaa": { signoffRequired: false },
			}),
		).toEqual([["on", false, ["root:aaa"]]]);
	});

	it("ignores an off stored by path, which stays a leftover", () => {
		expect(listed({ "path:/src/app": { signoffRequired: false } })).toEqual([
			["default", false, ["root:aaa"]],
			["off", true, ["path:/src/app"]],
		]);
	});

	it("clears the path entries on any choice", () => {
		const projects = {
			"path:/src/app": { signoffRequired: true, name: "app" },
			"path:/other": { signoffRequired: true },
		};
		const [row] = signoffProjects(identified, here, projects);
		if (!row) throw new Error("no row");
		for (const choice of ["on", "off", "default"] as const) {
			const next = withProjectSignoff(projects, row, choice);
			expect(next["path:/src/app"]).toBeUndefined();
			expect(next["path:/other"]).toEqual({ signoffRequired: true });
		}
		const kept = { "path:/src/app": { signoffRequired: true, other: 1 } as ProjectSettings };
		expect(withProjectSignoff(kept, row, "default")).toEqual({ "path:/src/app": { other: 1 } });
	});

	const clones = [...identified, { daemon: here, ...repo("aaa"), repoRoot: "/src/clone" }];
	const onAt = (...paths: string[]) =>
		Object.fromEntries(paths.map((p) => [`path:${p}`, { signoffRequired: true }]));
	const cloneRows = (projects: Record<string, ProjectSettings>) =>
		signoffProjects(clones, here, projects);

	it("reads on by path only when every folder has it", () => {
		expect(cloneRows(onAt("/src/app")).map((r) => [r.choice, r.stale])).toEqual([
			["default", false],
		]);
		expect(cloneRows(onAt("/src/app", "/src/clone")).map((r) => r.choice)).toEqual(["on"]);
		const byRoot = { ...onAt("/src/app"), "root:aaa": { signoffRequired: true } };
		expect(cloneRows(byRoot).map((r) => r.choice)).toEqual(["on"]);
	});

	it("clears a partial on with any choice", () => {
		const projects = onAt("/src/app");
		const [row] = cloneRows(projects);
		if (!row) throw new Error("no row");
		expect(withProjectSignoff(projects, row, "default")).toEqual({});
	});

	it("leaves another row's own path entry alone", () => {
		const rooms = [...clones, { daemon: here, repoRoot: "/src/app" }];
		const projects = onAt("/src/app", "/src/clone");
		const rows = signoffProjects(rooms, here, projects);
		const byKey = (key: string) => rows.find((r) => r.keys[0] === key);
		const root = byKey("root:aaa");
		if (!root) throw new Error("no row");
		expect(rows).toHaveLength(2);
		expect(byKey("path:/src/app")?.choice).toBe("on");
		expect(root.choice).toBe("on");
		expect(root.pathKeys).toEqual(["path:/src/clone"]);
		expect(withProjectSignoff(projects, root, "off")["path:/src/app"]).toEqual({
			signoffRequired: true,
		});
		// The left-out folder counts as covered only with its own "on".
		const other = signoffProjects(rooms, here, onAt("/src/clone"));
		expect(other.find((r) => r.keys[0] === "root:aaa")?.choice).toBe("default");
	});
});
