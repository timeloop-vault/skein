import { beforeEach, describe, expect, it, vi } from "vitest";
import { hk } from "./phaseTestSupport.ts";

const m = vi.hoisted(() => ({
	markSpawned: vi.fn(),
	adoptionForget: vi.fn(),
	shellForget: vi.fn(),
}));
vi.mock("./claudeVersionStore.ts", () => ({ claudeVersionStore: { markSpawned: m.markSpawned } }));
vi.mock("./startupAdoption.ts", () => ({ startupAdoption: { forget: m.adoptionForget } }));
vi.mock("./shellClaim.ts", () => ({ shellClaim: { forget: m.shellForget } }));

import type { EnsureResult } from "./harnessEnsure.ts";
import { resetProcessFreshness } from "./processFreshness.ts";
import { spawnedProfile } from "./spawnedEnvProfile.ts";
import { type ApplyEnsure, applyEnsureResult, forgetViewState } from "./terminalEnsureApply.ts";

const result = (over: Partial<EnsureResult> = {}): EnsureResult => ({
	started: true,
	id: "p1",
	injected: true,
	hermesHooks: false,
	mouseClicksDisabled: false,
	envProfile: "work",
	sidecarGeneration: null,
	opencodeVersion: null,
	sessionId: null,
	exited: false,
	...over,
});

const apply = (over: Partial<ApplyEnsure> = {}): ApplyEnsure => ({
	result: result(),
	harnessKey: hk("h1"),
	spawnStartedAt: 1234,
	...over,
});

beforeEach(() => {
	for (const f of Object.values(m)) f.mockReset();
	resetProcessFreshness();
});

describe("applyEnsureResult", () => {
	it("a started process gets fresh-process bookkeeping", () => {
		applyEnsureResult(apply());
		expect(m.markSpawned).toHaveBeenCalledWith(hk("h1"), 1234);
		expect(m.adoptionForget).toHaveBeenCalledWith(hk("h1"));
		expect(spawnedProfile(hk("h1"))).toBe("work");
	});

	it("a re-attach keeps every row as its own (spawnedAt 0) and forgets no adoption", () => {
		applyEnsureResult(apply({ result: result({ started: false }) }));
		expect(m.markSpawned).toHaveBeenCalledWith(hk("h1"), 0);
		expect(m.adoptionForget).not.toHaveBeenCalled();
	});

	it("uses the daemon's spawnedAtMs even when this call only attached (#848)", () => {
		applyEnsureResult(apply({ result: result({ started: false, spawnedAtMs: 5000 }) }));
		expect(m.markSpawned).toHaveBeenCalledWith(hk("h1"), 5000);
		expect(m.adoptionForget).not.toHaveBeenCalled();
	});

	it("a daemon-spawned process (started: false, newer spawnedAtMs) is fresh (#851)", () => {
		const out = applyEnsureResult(apply({ result: result({ started: false, spawnedAtMs: 5000 }) }));
		expect(out.freshProcess).toBe(true);
		expect(out.spawnedAtMs).toBe(5000);
	});

	it("a second ensure with the same spawnedAtMs is not fresh (#851)", () => {
		const r = result({ started: false, spawnedAtMs: 5000 });
		applyEnsureResult(apply({ result: r }));
		expect(applyEnsureResult(apply({ result: r })).freshProcess).toBe(false);
		const restarted = result({ started: false, spawnedAtMs: 6000 });
		expect(applyEnsureResult(apply({ result: restarted })).freshProcess).toBe(true);
	});

	it("without spawnedAtMs it falls back to started and the pre-call time (#851)", () => {
		const started = applyEnsureResult(apply());
		expect(started.freshProcess).toBe(true);
		expect(started.spawnedAtMs).toBe(1234);
		expect(applyEnsureResult(apply({ result: result({ started: false }) })).freshProcess).toBe(
			false,
		);
	});

	it("writes nothing back from the result: the daemon recorded the session and version (#755)", () => {
		const out = applyEnsureResult(
			apply({
				result: result({ sessionId: "s1", opencodeVersion: "v2" as never, opencodePort: 4001 }),
			}),
		);
		expect(out).toMatchObject({ sidecarGeneration: undefined, port: 4001 });
	});

	it("takes the port from the ensure result's opencodePort (#754)", () => {
		const out = applyEnsureResult(apply({ result: result({ opencodePort: 4777 }) }));
		expect(out.port).toBe(4777);
	});

	it("a null or absent opencodePort yields no port", () => {
		expect(
			applyEnsureResult(apply({ result: result({ opencodePort: null }) })).port,
		).toBeUndefined();
		expect(applyEnsureResult(apply()).port).toBeUndefined();
	});

	it("attaches by sidecar generation (no port) when the daemon started one", () => {
		const out = applyEnsureResult(
			apply({ result: result({ sidecarGeneration: 3, opencodePort: 4001 }) }),
		);
		expect(out).toMatchObject({ sidecarGeneration: 3, port: undefined });
	});
});

describe("forgetViewState", () => {
	it("drops the per-harness view state", () => {
		forgetViewState(hk("h1"));
		expect(m.shellForget).toHaveBeenCalledWith(hk("h1"));
		expect(m.adoptionForget).toHaveBeenCalledWith(hk("h1"));
		expect(spawnedProfile(hk("h1"))).toBeUndefined();
	});
});
