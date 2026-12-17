import { describe, expect, it } from "vitest";
import {
	agentLabel,
	observedAgents,
	opencodeVersionLabel,
	TOOL_DEFAULT_AGENT,
} from "./harnessAgent.ts";
import { hk } from "./phaseTestSupport.ts";

describe("agentLabel", () => {
	it("is null for kinds that take no --agent", () => {
		expect(agentLabel({ kind: "byoh", agent: "coder" }, undefined)).toBeNull();
		expect(agentLabel({ kind: "copilot" }, undefined)).toBeNull();
		expect(agentLabel({ kind: "files" }, undefined)).toBeNull();
	});

	it("says 'agent X' for Claude, which binds at launch", () => {
		const l = agentLabel({ kind: "claude", agent: "coder" }, undefined);
		expect(l).toMatchObject({ key: "agent", value: "coder" });
	});

	it("names the tool default rather than inventing a name", () => {
		expect(agentLabel({ kind: "claude" }, undefined)).toMatchObject({
			key: "agent",
			value: TOOL_DEFAULT_AGENT,
		});
		expect(agentLabel({ kind: "claude", agent: "  " }, undefined)?.value).toBe(TOOL_DEFAULT_AGENT);
	});

	it("never says 'agent X' for opencode, which can switch mid-session", () => {
		const l = agentLabel({ kind: "opencode", agent: "build", sessionId: "ses_1" }, undefined);
		expect(l).toMatchObject({ key: "started as", value: "build" });
		expect(agentLabel({ kind: "opencode" }, undefined)).toMatchObject({
			key: "started as",
			value: TOOL_DEFAULT_AGENT,
		});
	});

	it("prefers what opencode reported for the harness's own session", () => {
		const l = agentLabel(
			{ kind: "opencode", agent: "build", sessionId: "ses_1" },
			{ sessionId: "ses_1", agent: "plan" },
		);
		expect(l).toMatchObject({ key: "last message to", value: "plan" });
	});

	it("ignores a subagent's child session on the same event stream", () => {
		const l = agentLabel(
			{ kind: "opencode", agent: "build", sessionId: "ses_root" },
			{ sessionId: "ses_child", agent: "explore" },
		);
		expect(l).toMatchObject({ key: "started as", value: "build" });
	});

	it("does not trust an observation before the session id is captured", () => {
		const l = agentLabel(
			{ kind: "opencode", agent: "build" },
			{ sessionId: "ses_x", agent: "plan" },
		);
		expect(l).toMatchObject({ key: "started as", value: "build" });
	});

	it("ignores an observation for a kind that cannot switch", () => {
		const l = agentLabel(
			{ kind: "claude", agent: "coder", sessionId: "s" },
			{ sessionId: "s", agent: "plan" },
		);
		expect(l).toMatchObject({ key: "agent", value: "coder" });
	});
});

describe("observedAgents", () => {
	it("notifies on change, not on a repeat, and forgets", () => {
		let calls = 0;
		const off = observedAgents.subscribe(hk("h-obs"), () => {
			calls += 1;
		});
		observedAgents.record(hk("h-obs"), "s", "plan");
		observedAgents.record(hk("h-obs"), "s", "plan");
		expect(calls).toBe(1);
		observedAgents.record(hk("h-obs"), "s", "build");
		expect(calls).toBe(2);
		expect(observedAgents.get(hk("h-obs"))).toEqual({ sessionId: "s", agent: "build" });
		observedAgents.forget(hk("h-obs"));
		expect(observedAgents.get(hk("h-obs"))).toBeUndefined();
		expect(calls).toBe(3);
		off();
		observedAgents.record(hk("h-obs"), "s", "plan");
		expect(calls).toBe(3);
		observedAgents.forget(hk("h-obs"));
	});
});

describe("opencodeVersionLabel (#675)", () => {
	it("words an opencode harness's recorded version", () => {
		const opencodeVersion = { major: 1, version: "1.19.5" };
		expect(opencodeVersionLabel({ kind: "opencode", opencodeVersion })).toBe("opencode 1.19.5");
	});
	it("is null for other kinds and when absent", () => {
		expect(opencodeVersionLabel({ kind: "opencode" })).toBeNull();
		expect(
			opencodeVersionLabel({ kind: "claude", opencodeVersion: { major: 1, version: "1" } }),
		).toBeNull();
	});
});
