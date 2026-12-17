import { describe, expect, it } from "vitest";
import {
	activityToStatus,
	aggregateRoomStatus,
	delegationSummary,
	effectiveStatus,
	harnessDisplayStatus,
	higherPriorityStatus,
	statusLabel,
} from "./harnessActivityLabels.ts";
import { hk, mkActivity } from "./phaseTestSupport.ts";

describe("question wording (#912)", () => {
	it("reads 'question' for a question permission, dropping the tool", () => {
		expect(
			statusLabel("permission", {
				permissionTool: "AskUserQuestion",
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: true,
			}),
		).toBe("question");
	});
	it("keeps the subagent name", () => {
		expect(
			statusLabel("permission", {
				permissionTool: "AskUserQuestion",
				permissionAgentType: "explore",
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: true,
			}),
		).toBe("question · explore");
	});
	it("reads 'question' for waiting with a question open", () => {
		expect(
			statusLabel("waiting", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: true,
			}),
		).toBe("question");
	});
	it("leaves a real permission and an absent flag alone", () => {
		expect(
			statusLabel("permission", {
				permissionTool: "Bash",
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: false,
			}),
		).toBe("permission needed · Bash");
		expect(
			statusLabel("permission", {
				permissionTool: "Bash",
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: undefined,
			}),
		).toBe("permission needed · Bash");
		expect(
			statusLabel("waiting", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: false,
			}),
		).toBe("waiting");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 0,
				question: true,
			}),
		).toBe("running");
	});
	it("harnessDisplayStatus threads the flag from the activity", () => {
		const q = harnessDisplayStatus(
			true,
			mkActivity("permission", { permissionTool: "AskUserQuestion", question: true }),
			0,
		);
		expect(q).toEqual({ status: "permission", label: "question" });
		expect(harnessDisplayStatus(true, mkActivity("waiting", { question: true }), 1).label).toBe(
			"question",
		);
		expect(
			harnessDisplayStatus(true, mkActivity("permission", { permissionTool: "Bash" }), 0).label,
		).toBe("permission needed · Bash");
	});
});

describe("activityToStatus / statusLabel", () => {
	it("maps the permission phase to the permission status", () => {
		expect(activityToStatus(mkActivity("permission", { permissionTool: "Bash" }))).toBe(
			"permission",
		);
	});

	it("reads as 'permission needed' plus the tool when known", () => {
		expect(statusLabel("permission", { permissionTool: "Bash" })).toBe("permission needed · Bash");
		expect(statusLabel("permission", { permissionTool: null })).toBe("permission needed");
		expect(statusLabel("permission")).toBe("permission needed");
	});

	it("names the subagent when the dialog belongs to one (#298)", () => {
		expect(
			statusLabel("permission", { permissionTool: "Bash", permissionAgentType: "explore" }),
		).toBe("permission needed · explore · Bash");
		expect(
			statusLabel("permission", { permissionTool: null, permissionAgentType: "explore" }),
		).toBe("permission needed · explore");
		expect(statusLabel("permission", { permissionTool: "Bash", permissionAgentType: null })).toBe(
			"permission needed · Bash",
		);
		expect(
			statusLabel("permission", { permissionTool: "Bash", permissionAgentType: undefined }),
		).toBe("permission needed · Bash");
	});

	it("passes other statuses through unchanged", () => {
		expect(statusLabel("waiting")).toBe("waiting");
		expect(statusLabel("running")).toBe("running");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 1,
			}),
		).toBe("background · 1 task");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
				workingTaskCount: 3,
			}),
		).toBe("background · 3 tasks");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 2,
				workingTaskCount: 1,
			}),
		).toBe("delegating · 2 agents, 1 task");
		expect(
			statusLabel("waiting", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 2,
				workingTaskCount: 1,
			}),
		).toBe("waiting");
		expect(
			statusLabel("permission", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 2,
				workingTaskCount: 1,
			}),
		).toBe("permission needed");
	});

	it("reads 'delegating · N agents' for a running harness with working subagents (#277)", () => {
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 2,
			}),
		).toBe("delegating · 2 agents");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 1,
			}),
		).toBe("delegating · 1 agent");
		expect(
			statusLabel("running", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 0,
			}),
		).toBe("running");
		expect(statusLabel("running")).toBe("running");
	});

	it("ignores the working-subagent count for any status but running", () => {
		expect(
			statusLabel("waiting", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 3,
			}),
		).toBe("waiting");
		expect(
			statusLabel("permission", {
				permissionTool: null,
				permissionAgentType: null,
				workingSubagentCount: 3,
			}),
		).toBe("permission needed");
		expect(
			statusLabel("permission", {
				permissionTool: "Bash",
				permissionAgentType: null,
				workingSubagentCount: 3,
			}),
		).toBe("permission needed · Bash");
		expect(
			statusLabel("permission", {
				permissionTool: "Bash",
				permissionAgentType: "explore",
				workingSubagentCount: 3,
			}),
		).toBe("permission needed · explore · Bash");
	});
});

describe("delegationSummary", () => {
	it("is null for zero", () => {
		expect(delegationSummary(0)).toBeNull();
	});

	it("is singular for one, plural otherwise", () => {
		expect(delegationSummary(1)).toBe("1 delegated agent finished");
		expect(delegationSummary(3)).toBe("3 delegated agents finished");
	});
});

describe("effectiveStatus", () => {
	it("does not downgrade permission when acknowledged", () => {
		const a = mkActivity("permission", { permissionTool: "Bash" });
		expect(effectiveStatus(a, 0)).toBe("permission");
		expect(effectiveStatus(a, 1)).toBe("permission");
	});

	it("still downgrades acknowledged waiting to idle", () => {
		expect(effectiveStatus(mkActivity("waiting"), 0)).toBe("idle");
	});
});

describe("higherPriorityStatus (room aggregate ranking)", () => {
	it("ranks permission above waiting", () => {
		expect(higherPriorityStatus("waiting", "permission")).toBe("permission");
		expect(higherPriorityStatus("permission", "waiting")).toBe("permission");
	});

	it("ranks waiting above running, idle and exited", () => {
		expect(higherPriorityStatus("waiting", "running")).toBe("waiting");
		expect(higherPriorityStatus("idle", "waiting")).toBe("waiting");
		expect(higherPriorityStatus("exited", "waiting")).toBe("waiting");
	});
});

describe("aggregateRoomStatus (#290)", () => {
	it("returns idle for a room with no harnesses", () => {
		expect(aggregateRoomStatus([], () => null)).toBe("idle");
	});

	it("returns idle when no harness in the room has an activity record", () => {
		const refs = [{ key: hk("h_files") }, { key: hk("h_other") }];
		expect(aggregateRoomStatus(refs, () => undefined)).toBe("idle");
	});

	it("aggregates across a mix of recorded and unrecorded harnesses", () => {
		const records = new Map([[hk("a"), mkActivity("running")]]);
		const refs = [{ key: hk("h_files") }, { key: hk("a") }];
		expect(aggregateRoomStatus(refs, (key) => records.get(key))).toBe("running");
	});

	it("downgrades waiting to idle with no pending notifications", () => {
		const records = new Map([[hk("a"), mkActivity("waiting")]]);
		const refs = [{ key: hk("a"), pendingNotifications: 0 }];
		expect(aggregateRoomStatus(refs, (key) => records.get(key))).toBe("idle");
	});

	it("keeps waiting when notifications are pending", () => {
		const records = new Map([[hk("a"), mkActivity("waiting")]]);
		const refs = [{ key: hk("a"), pendingNotifications: 1 }];
		expect(aggregateRoomStatus(refs, (key) => records.get(key))).toBe("waiting");
	});
});
