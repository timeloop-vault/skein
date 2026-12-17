import { beforeEach, describe, expect, it, vi } from "vitest";

// #732: client-only phase inputs are forwarded to the daemon, exactly once.

const h = vi.hoisted(() => ({
	calls: [] as Array<{ cmd: string; args: Record<string, unknown> }>,
}));

vi.mock("@tauri-apps/api/core", () => ({
	Channel: class {
		onmessage: (e: unknown) => void = () => {};
	},
	invoke: (cmd: string, args: Record<string, unknown>) => {
		h.calls.push({ cmd, args });
		return Promise.resolve();
	},
}));
vi.mock("./frontendLog.ts", () => ({ logBoth: vi.fn(), logToRust: vi.fn() }));

import { asDaemonId } from "./daemonKeys.ts";
import { harnessActivity } from "./harnessActivity.ts";
import { sendPhaseInput } from "./phaseInput.ts";
import { resetPhaseMirror } from "./phaseMirror.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const forwarded = () => h.calls.filter((c) => c.cmd === "harness_phase_input").map((c) => c.args);

beforeEach(() => {
	h.calls.length = 0;
	resetPhaseMirror();
});

describe("store methods forward their phase input", () => {
	it("recordInput", () => {
		harnessActivity.recordInput(hk("a"), "x", { emptyComposer: true });
		harnessActivity.recordInput(hk("a"), "y");
		expect(forwarded()).toEqual([
			{
				daemon: TEST_DAEMON,
				harnessId: "a",
				input: { kind: "input", data: "x", emptyComposer: true },
			},
			{
				daemon: TEST_DAEMON,
				harnessId: "a",
				input: { kind: "input", data: "y", emptyComposer: false },
			},
		]);
	});

	it.each([
		["muteInducedOutput", "muteInducedOutput"],
		["noteLaunchSignal", "launchSignal"],
	] as const)("%s", (method, kind) => {
		harnessActivity[method](hk("b"));
		expect(forwarded()).toEqual([{ daemon: TEST_DAEMON, harnessId: "b", input: { kind } }]);
	});

	it.each([
		[{ kind: "startFailed" }],
		[{ kind: "restartRequested", source: "user-restart" }],
		[{ kind: "restartRequested", source: "version-auto-restart" }],
	] as const)("sendPhaseInput passes %j through unchanged", (input) => {
		sendPhaseInput(hk("e"), input);
		expect(forwarded()).toEqual([{ daemon: TEST_DAEMON, harnessId: "e", input }]);
	});

	it("sessionSwitched", () => {
		harnessActivity.sessionSwitched(hk("d"), "fork");
		expect(forwarded()).toEqual([
			{ daemon: TEST_DAEMON, harnessId: "d", input: { kind: "sessionSwitched", switch: "fork" } },
		]);
	});

	it("sends the daemon of the key and the bare harness id", () => {
		const other = asDaemonId("d-other");
		sendPhaseInput(hk("same", other), { kind: "startFailed" });
		sendPhaseInput(hk("same"), { kind: "startFailed" });
		expect(forwarded()).toEqual([
			{ daemon: other, harnessId: "same", input: { kind: "startFailed" } },
			{ daemon: TEST_DAEMON, harnessId: "same", input: { kind: "startFailed" } },
		]);
	});
});
