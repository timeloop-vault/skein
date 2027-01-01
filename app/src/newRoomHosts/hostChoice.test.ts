import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import {
	HOST_GONE,
	noRootHint,
	optionText,
	pathScopeWording,
	startingFolder,
	targetProblem,
	worktreeRootProblem,
} from "./hostChoice.ts";
import type { HostOption } from "./hostOptions.ts";
import { worktreeOutsideRootMessage } from "./hostPaths.ts";

const id = (s: string) => s as DaemonId;
const local: HostOption = {
	daemon: id("l"),
	label: "This computer",
	isLocal: true,
	disabled: false,
};
const remote = (extra: Partial<HostOption> = {}): HostOption => ({
	daemon: id("r"),
	label: "buildbox",
	isLocal: false,
	disabled: false,
	root: "/srv/work",
	...extra,
});

describe("startingFolder", () => {
	it("local: last, else the default", () => {
		expect(startingFolder({ option: local, last: "/a", localDefault: "/d" })).toBe("/a");
		expect(startingFolder({ option: local, last: null, localDefault: "/d" })).toBe("/d");
	});
	it("remote: last under the root, else the root", () => {
		expect(startingFolder({ option: remote(), last: "/srv/work/app", localDefault: "/d" })).toBe(
			"/srv/work/app",
		);
		expect(startingFolder({ option: remote(), last: "/elsewhere", localDefault: "/d" })).toBe(
			"/srv/work",
		);
		expect(startingFolder({ option: remote(), last: null, localDefault: "/d" })).toBe("/srv/work");
	});
	it("remote without a known root starts empty, never with a local path", () => {
		const o = remote();
		delete o.root;
		expect(startingFolder({ option: o, last: "/a", localDefault: "/d" })).toBe("");
	});
});

describe("worktreeRootProblem", () => {
	const base = { remoteRoot: "/srv/work", branchMode: "worktree" as const };
	it("flags a worktree outside the root", () => {
		expect(worktreeRootProblem({ ...base, worktreePath: "/srv/work-wt/x" })).toBe(
			worktreeOutsideRootMessage("/srv/work"),
		);
	});
	it("accepts one under the root, an unknown path, current mode and local", () => {
		expect(worktreeRootProblem({ ...base, worktreePath: "/srv/work/wt/x" })).toBeNull();
		expect(worktreeRootProblem({ ...base, worktreePath: "" })).toBeNull();
		// a kept (non-empty) proposal outside the root is still flagged
		expect(worktreeRootProblem({ ...base, worktreePath: "/srv/repo-wt/x" })).not.toBeNull();
		expect(
			worktreeRootProblem({ ...base, branchMode: "current", worktreePath: "/other" }),
		).toBeNull();
		expect(
			worktreeRootProblem({ remoteRoot: undefined, branchMode: "worktree", worktreePath: "/o" }),
		).toBeNull();
	});
});

describe("targetProblem", () => {
	it("is clear for a usable target and for an unknown local id", () => {
		expect(targetProblem([local, remote()], id("r"))).toBeNull();
		expect(targetProblem([local], null)).toBeNull();
	});
	it("names the reason of a disabled target", () => {
		const o = remote({ disabled: true, reason: "not connected" });
		expect(targetProblem([local, o], id("r"))).toBe("not connected");
	});
	it("says where to set a missing workspace root", () => {
		const o = remote({ disabled: true, reason: "no workspace root" });
		const text =
			"No workspace root on buildbox. Set it on that computer, in Settings, This computer. Without the app: skeind accept on --workspace-root <folder>, or add --workspace-root to the command that starts skeind if it has --listen.";
		expect(targetProblem([local, o], id("r"))).toBe(text);
		expect(noRootHint([local, o])).toBe(text);
		expect(noRootHint([local, remote()])).toBeNull();
	});
	it("flags a target that left the options", () => {
		expect(targetProblem([local], id("r"))).toBe(HOST_GONE);
	});
});

describe("optionText", () => {
	it("appends the reason to a disabled option only", () => {
		expect(optionText(remote({ disabled: true, reason: "no workspace root" }))).toBe(
			"buildbox (no workspace root)",
		);
		expect(optionText(remote())).toBe("buildbox");
	});
});

describe("pathScopeWording", () => {
	it("words the scope codes plainly, bare or inside a message", () => {
		expect(pathScopeWording("outside_remote_scope")).toBe(
			"That folder is outside this host's workspace root.",
		);
		expect(pathScopeWording("git: outside_workspace_root")).toBe(
			"That folder is outside this host's workspace root.",
		);
		expect(pathScopeWording("no_workspace_root")).toContain("no workspace folder");
	});
	it("leaves anything else alone", () => {
		expect(pathScopeWording("git: boom")).toBe("git: boom");
	});
});
