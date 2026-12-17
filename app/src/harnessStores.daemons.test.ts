// Two daemons can hold a harness with the same id (#986): every module-level
// store keyed by harness keeps their entries apart, and the sends name the
// daemon the harness lives on.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("./frontendLog.ts", () => ({ logBoth: vi.fn(), logToRust: vi.fn() }));

import { claudeVersionStore } from "./claudeVersionStore.ts";
import { applyResponse } from "./contextSize.ts";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import { filesRegistry } from "./filesRegistry.ts";
import { checkGate } from "./gateCheck.ts";
import { observedAgents } from "./harnessAgent.ts";
import { deliverMailNow, harnessInput, sendPrompt } from "./harnessInput.ts";
import { mailHold } from "./mailHold.ts";
import { mailStore } from "./mailStore.ts";
import { hk } from "./phaseTestSupport.ts";
import { effectiveSessionId, forgetReported, noteReported } from "./reportedSessions.ts";
import { shellClaim } from "./shellClaim.ts";
import { recordSpawnedProfile, spawnedProfile } from "./spawnedEnvProfile.ts";
import { startupAdoption } from "./startupAdoption.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const B = asDaemonId("d-other");
const A1 = hk("h1");
const B1 = hk("h1", B);

beforeEach(() => {
	invoke.mockReset();
	claudeVersionStore.reset();
});
afterEach(() => {
	for (const k of [A1, B1]) {
		mailStore.forget(k);
		mailHold.forget(k);
		forgetReported(k);
		shellClaim.forget(k);
		startupAdoption.forget(k);
		observedAgents.forget(k);
	}
});

describe("harnessInput", () => {
	it("keeps targets, drafts and the user-input count apart", () => {
		const pasteA = vi.fn();
		const offA = harnessInput.register(A1, { paste: pasteA, bracketedPaste: () => true });
		expect(harnessInput.isRegistered(A1)).toBe(true);
		expect(harnessInput.isRegistered(B1)).toBe(false);
		expect(harnessInput.bracketedPaste(B1)).toBe(false);

		harnessInput.noteUserInput(A1);
		harnessInput.noteUserInput(A1);
		harnessInput.noteDraftEvent(A1, { type: "key", key: "a" });
		expect(harnessInput.userInputCount(A1)).toBe(2);
		expect(harnessInput.userInputCount(B1)).toBe(0);
		expect(harnessInput.draft(A1).kind).toBe("typed");
		expect(harnessInput.draft(B1).kind).toBe("clean");

		const offB = harnessInput.register(B1, { paste: vi.fn(), bracketedPaste: () => false });
		offA();
		expect(harnessInput.isRegistered(B1)).toBe(true);
		offB();
	});

	it("tells the facts subscribers which daemon's harness changed", () => {
		const seen: string[] = [];
		const off = harnessInput.subscribeFacts((k) => seen.push(k));
		harnessInput.noteUserInput(B1);
		off();
		expect(seen).toEqual([B1]);
	});
});

describe("send and gate check", () => {
	it("send the daemon of the key with the bare id", async () => {
		invoke.mockResolvedValue({ ok: true });
		await sendPrompt(B1, "do it");
		await deliverMailNow(B1);
		await checkGate(B1, null, "insert");
		expect(invoke.mock.calls).toEqual([
			["harness_send_prompt", { daemon: B, harnessId: "h1", body: "do it" }],
			["mail_deliver_now", { daemon: B, harnessId: "h1" }],
			["harness_gate_check", { daemon: B, harnessId: "h1", body: null, mode: "insert" }],
		]);
	});

	it("name the first daemon for its own harness", async () => {
		invoke.mockResolvedValue({ ok: true });
		await sendPrompt(A1, "x");
		expect(invoke).toHaveBeenCalledWith("harness_send_prompt", {
			daemon: TEST_DAEMON,
			harnessId: "h1",
			body: "x",
		});
	});
});

describe("filesRegistry", () => {
	it("does not show one daemon's dirty buffers for the other's harness", () => {
		const offA = filesRegistry.register(A1, { dirtyNames: () => ["a.txt"] });
		expect(filesRegistry.dirtyNames(A1)).toEqual(["a.txt"]);
		expect(filesRegistry.dirtyNames(B1)).toEqual([]);
		expect(filesRegistry.anyDirty([B1])).toEqual([]);
		const offB = filesRegistry.register(B1, { dirtyNames: () => ["b.txt"] });
		expect(filesRegistry.anyDirty([A1, B1])).toEqual(["a.txt", "b.txt"]);
		offA();
		expect(filesRegistry.dirtyNames(B1)).toEqual(["b.txt"]);
		offB();
	});
});

describe("mail stores", () => {
	it("keep unread marks and holds per daemon", () => {
		mailStore.set(A1, 2, ["x"]);
		expect(mailStore.get(A1).count).toBe(2);
		expect(mailStore.get(B1).count).toBe(0);
		const heard = vi.fn();
		const off = mailStore.subscribe(B1, heard);
		mailStore.set(A1, 3, ["x"]);
		expect(heard).not.toHaveBeenCalled();
		off();

		mailHold.set(B1, true);
		expect(mailHold.get(B1).held).toBe(true);
		expect(mailHold.get(A1).held).toBe(false);
	});
});

describe("claudeVersionStore", () => {
	it("keeps the running version and refusal per daemon", () => {
		claudeVersionStore.setInstalled("2.0.0");
		claudeVersionStore.markSpawned(A1, 100);
		claudeVersionStore.markSpawned(B1, 100);
		claudeVersionStore.recordRunning(B1, "1.0.0", 200);
		expect(claudeVersionStore.notice(B1)).not.toBeNull();
		expect(claudeVersionStore.notice(A1)).toBeNull();
		claudeVersionStore.setRefusal(A1, "busy");
		expect(claudeVersionStore.refusal(B1)).toBeNull();
		claudeVersionStore.forget(A1);
		expect(claudeVersionStore.notice(B1)).not.toBeNull();
	});
});

describe("reportedSessions", () => {
	it("a pending session id of one daemon does not shadow the other's record", () => {
		noteReported(A1, "sess-a");
		expect(effectiveSessionId(A1, "old")).toBe("sess-a");
		expect(effectiveSessionId(B1, "old")).toBe("old");
	});
});

describe("other per-harness stores", () => {
	it("spawned profiles, observed agents, shell claims and adoption candidates", () => {
		recordSpawnedProfile(A1, "p");
		expect(spawnedProfile(A1)).toBe("p");
		expect(spawnedProfile(B1)).toBeUndefined();

		observedAgents.record(A1, "s", "plan");
		expect(observedAgents.get(B1)).toBeUndefined();

		shellClaim.noteSpawn(A1, "claude", "/bin/zsh");
		expect(shellClaim.isShell(A1)).toBe(true);
		expect(shellClaim.isShell(B1)).toBe(false);

		startupAdoption.note(A1, roomKey(TEST_DAEMON, "r"), "bound", "cand");
		expect(startupAdoption.pending(B1)).toBeNull();
		expect(startupAdoption.harnessIds()).toEqual([A1]);
	});
});

describe("context sizes", () => {
	it("a response from one daemon sets only that daemon's harness", () => {
		const issued = new Map([
			[A1, 1],
			[B1, 1],
		]);
		const tracked = new Set([A1, B1]);
		const rows = [{ harnessId: "h1", tokens: 50, timestampMs: 0 }];
		const out = applyResponse(B, new Map(), issued, issued, tracked, rows);
		expect(out.get(B1)).toBe(50);
		expect(out.has(A1)).toBe(false);
	});
});
