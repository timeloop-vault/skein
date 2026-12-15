import { describe, expect, it } from "vitest";
import {
	buildHarness,
	buildRoom,
	claimedSessionIdsOf,
	harnessDisplayName,
	resolveAgentName,
	withHarnessName,
} from "./harnessCreation.ts";
import type { Room } from "./types.ts";

const room = (sessionId?: string): Room =>
	buildRoom({
		roomId: "s1",
		harness: buildHarness({
			id: "h1",
			kind: "claude",
			name: "main",
			cwd: "/x",
			cmd: ["claude"],
			sessionId,
			agentName: undefined,
		}),
		cwd: "/x",
		task: "t",
		folderName: "x",
	});

describe("harnessCreation", () => {
	it("builds a pty harness as running/live, with cmd and optional fields only when set", () => {
		const h = buildHarness({
			id: "h",
			kind: "claude",
			name: "main",
			cwd: "/x",
			cmd: ["claude"],
			sessionId: "sid",
			agentName: "a",
		});
		expect(h).toMatchObject({
			status: "running",
			live: true,
			cmd: ["claude"],
			sessionId: "sid",
			agent: "a",
		});
		const bare = buildHarness({
			id: "h",
			kind: "files",
			name: "files-1",
			cwd: "/x",
			cmd: undefined,
			sessionId: undefined,
			agentName: undefined,
		});
		expect(bare).toMatchObject({ status: "idle", model: "" });
		for (const k of ["live", "cmd", "sessionId", "agent"]) expect(k in bare).toBe(false);
	});

	it("names harnesses by kind label, files/design by kind", () => {
		expect(harnessDisplayName("files", 0)).toBe("files-1");
		expect(harnessDisplayName("design", 2)).toBe("design-3");
	});

	it("drops a blank or unsupported agent", () => {
		expect(resolveAgentName("claude", "  ")).toBeUndefined();
		expect(resolveAgentName("byoh", "x")).toBeUndefined();
		expect(resolveAgentName("claude", "x")).toBe("x");
	});

	it("collects claimed session ids", () => {
		expect([...claimedSessionIdsOf([room("a"), room()])]).toEqual(["a"]);
	});
});

describe("withHarnessName", () => {
	it("renames only the target harness, and no-ops on the same name", () => {
		const rooms = [room("sid")];
		const renamed = withHarnessName(rooms, "s1", "h1", "planner");
		expect(renamed[0]?.harnesses[0]?.name).toBe("planner");
		expect(renamed[0]?.harnesses[0]?.sessionId).toBe("sid");
		expect(rooms[0]?.harnesses[0]?.name).toBe("main");
		expect(withHarnessName(renamed, "s1", "h1", "planner")).toBe(renamed);
		expect(withHarnessName(rooms, "s1", "other", "planner")).toBe(rooms);
	});
});
