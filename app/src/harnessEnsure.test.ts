import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
const drainRoomsBounded = vi.fn();
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: () => drainRoomsBounded() }));

import {
	defaultEnsureDeps,
	detachHarness,
	ENSURE_ATTEMPTS,
	ENSURE_BACKOFF_MS,
	type EnsureArgs,
	type EnsureDeps,
	type EnsureResult,
	ensureRunning,
} from "./harnessEnsure.ts";

const args = {
	roomId: "r1",
	harnessId: "h1",
	rows: 24,
	cols: 80,
	envProfile: undefined,
	expectCmd: ["claude", "--x"],
	expectLaunch: { mode: "tool" },
	onEvent: {},
} as unknown as EnsureArgs;

const ok = { started: true, id: "p1" } as unknown as EnsureResult;

function deps(over: Partial<EnsureDeps> = {}) {
	return {
		drain: vi.fn(async () => {}),
		call: vi.fn(async () => ok),
		sleep: vi.fn(async (_ms: number) => {}),
		isCancelled: vi.fn(() => false),
		...over,
	};
}

beforeEach(() => {
	invoke.mockReset();
	drainRoomsBounded.mockReset();
});

describe("ensureRunning", () => {
	it("drains, then calls with expectCmd and a null envProfile", async () => {
		const order: string[] = [];
		const d = deps({
			drain: vi.fn(async () => void order.push("drain")),
			call: vi.fn(async () => {
				order.push("call");
				return ok;
			}),
		});
		await expect(ensureRunning(args, d)).resolves.toBe(ok);
		expect(order).toEqual(["drain", "call"]);
		expect(d.call).toHaveBeenCalledWith({
			roomId: "r1",
			harnessId: "h1",
			rows: 24,
			cols: 80,
			envProfile: null,
			expectCmd: ["claude", "--x"],
			expectLaunch: { mode: "tool" },
			onEvent: args.onEvent,
		});
	});

	it("forwards runShell when given and omits it otherwise (#932)", async () => {
		const d = deps();
		await ensureRunning({ ...args, runShell: ["sh"] }, d);
		expect(d.call).toHaveBeenCalledWith(expect.objectContaining({ runShell: ["sh"] }));
		const call = vi.fn(async (_a: Record<string, unknown>) => ok);
		await ensureRunning(args, deps({ call }));
		expect(call.mock.calls[0]?.[0]).not.toHaveProperty("runShell");
	});

	it.each(["stale_record", "unknown_harness"])("retries on %s then succeeds", async (code) => {
		const call = vi
			.fn()
			.mockRejectedValueOnce(`${code}: nope`)
			.mockRejectedValueOnce(new Error(`${code}: nope`))
			.mockResolvedValue(ok);
		const d = deps({ call });
		await expect(ensureRunning(args, d)).resolves.toBe(ok);
		expect(call).toHaveBeenCalledTimes(3);
		expect(d.drain).toHaveBeenCalledTimes(3);
		expect(vi.mocked(d.sleep).mock.calls).toEqual([[ENSURE_BACKOFF_MS], [ENSURE_BACKOFF_MS * 2]]);
	});

	it.each([
		["tool", { mode: "tool" }],
		["shell", { mode: "shell", argv: ["/bin/zsh", "-l"] }],
	])(
		"sends expectLaunch for a %s launch and retries a launch-mismatch stale_record",
		async (_n, launch) => {
			const a = { ...args, expectLaunch: launch } as unknown as EnsureArgs;
			const call = vi
				.fn()
				.mockRejectedValueOnce("stale_record: launch differs")
				.mockResolvedValue(ok);
			const d = deps({ call });
			await expect(ensureRunning(a, d)).resolves.toBe(ok);
			expect(call).toHaveBeenCalledTimes(2);
			for (const c of call.mock.calls) {
				expect(c[0]).toMatchObject({ expectCmd: ["claude", "--x"], expectLaunch: launch });
			}
		},
	);

	it("gives up after 4 attempts and throws the last error", async () => {
		const call = vi.fn().mockRejectedValue("stale_record: still stale");
		const d = deps({ call });
		await expect(ensureRunning(args, d)).rejects.toThrow("stale_record: still stale");
		expect(ENSURE_ATTEMPTS).toBe(4);
		expect(call).toHaveBeenCalledTimes(4);
		expect(d.drain).toHaveBeenCalledTimes(4);
		expect(d.sleep).toHaveBeenCalledTimes(3);
	});

	it("throws other errors at once, without retry", async () => {
		const call = vi.fn().mockRejectedValue("spawn_failed: boom");
		const d = deps({ call });
		await expect(ensureRunning(args, d)).rejects.toThrow("spawn_failed: boom");
		expect(call).toHaveBeenCalledTimes(1);
		expect(d.sleep).not.toHaveBeenCalled();
	});

	it("does not retry a code that merely ends in a retryable one", async () => {
		const call = vi.fn().mockRejectedValue("not_stale_record: x");
		await expect(ensureRunning(args, deps({ call }))).rejects.toThrow();
		expect(call).toHaveBeenCalledTimes(1);
	});

	it("returns null without calling when cancelled after the drain", async () => {
		const d = deps({ isCancelled: vi.fn(() => true) });
		await expect(ensureRunning(args, d)).resolves.toBeNull();
		expect(d.call).not.toHaveBeenCalled();
	});

	it("sends no restart flag: a restart is the record's, not the call's (#759)", async () => {
		const call = vi.fn(async (_a: Record<string, unknown>) => ok);
		await ensureRunning(args, deps({ call }));
		const sent = call.mock.calls[0]?.[0] as Record<string, unknown>;
		expect(sent).not.toHaveProperty("restart");
	});

	it("passes a `stopped` refusal through without retrying", async () => {
		const call = vi.fn().mockRejectedValue("stopped: the harness is set to stay stopped");
		await expect(ensureRunning(args, deps({ call }))).rejects.toThrow("stopped:");
		expect(call).toHaveBeenCalledTimes(1);
	});

	it("returns null without calling again when cancelled during the backoff", async () => {
		let cancelled = false;
		const call = vi.fn().mockRejectedValue("stale_record: x");
		const d = deps({
			call,
			isCancelled: () => cancelled,
			sleep: vi.fn(async () => {
				cancelled = true;
			}),
		});
		await expect(ensureRunning(args, d)).resolves.toBeNull();
		expect(call).toHaveBeenCalledTimes(1);
	});
});

describe("defaultEnsureDeps", () => {
	it("calls harness_ensure_running through invoke and drains via drainRoomsBounded", async () => {
		invoke.mockResolvedValue(ok);
		drainRoomsBounded.mockResolvedValue(undefined);
		const d = defaultEnsureDeps(() => false);
		await d.drain();
		expect(drainRoomsBounded).toHaveBeenCalledTimes(1);
		await expect(d.call({ a: 1 })).resolves.toBe(ok);
		expect(invoke).toHaveBeenCalledWith("harness_ensure_running", { a: 1 });
	});
});

describe("detachHarness", () => {
	it("invokes harness_detach with the id and attach id", () => {
		invoke.mockResolvedValue(undefined);
		detachHarness("h1", 7);
		expect(invoke).toHaveBeenCalledTimes(1);
		expect(invoke).toHaveBeenCalledWith("harness_detach", { harnessId: "h1", attachId: 7 });
	});

	it("sends null for a missing attach id", () => {
		invoke.mockResolvedValue(undefined);
		detachHarness("h1", undefined);
		expect(invoke).toHaveBeenCalledWith("harness_detach", { harnessId: "h1", attachId: null });
	});

	it("swallows a rejection with a warning", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		invoke.mockRejectedValue(new Error("gone"));
		detachHarness("h1", 1);
		await new Promise((r) => setTimeout(r, 0));
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});
});
