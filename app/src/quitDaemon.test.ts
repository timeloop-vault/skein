import { describe, expect, it, vi } from "vitest";
import {
	type DaemonStatus,
	daemonQuitStep,
	harnessLine,
	type QuitDaemonDeps,
	type RunningHarness,
	STATUS_TIMEOUT_MS,
	stopConfirmMessage,
	stopConfirmTitle,
} from "./quitDaemon.ts";

const h = (n: number, over: Partial<RunningHarness> = {}): RunningHarness => ({
	harnessId: `h${n}`,
	roomId: `r${n}`,
	roomName: `room ${n}`,
	harnessName: `claude ${n}`,
	kind: "claude",
	...over,
});
const many = (n: number) => Array.from({ length: n }, (_, i) => h(i + 1));
const status = (running: RunningHarness[]): DaemonStatus => ({ pid: 1, running });

function deps(over: Partial<QuitDaemonDeps> = {}) {
	const d = {
		enabled: vi.fn(() => true),
		status: vi.fn(async () => status([])),
		stop: vi.fn(async () => status([])),
		confirm: vi.fn(async () => true),
		delay: vi.fn(() => new Promise<void>(() => {})),
		log: vi.fn(),
		...over,
	};
	return d as typeof d & QuitDaemonDeps;
}

describe("harness list text", () => {
	it("falls back to kind, then id, for empty names", () => {
		expect(harnessLine(h(1))).toBe("room 1 · claude 1");
		expect(harnessLine(h(1, { harnessName: "" }))).toBe("room 1 · claude");
		expect(harnessLine(h(1, { harnessName: "", kind: "" }))).toBe("room 1 · h1");
		expect(harnessLine(h(1, { roomName: "  " }))).toBe("r1 · claude 1");
	});
	it("titles pluralise", () => {
		expect(stopConfirmTitle(1)).toBe("Quit Skein and stop 1 harness?");
		expect(stopConfirmTitle(3)).toBe("Quit Skein and stop 3 harnesses?");
	});
	it("lists 1, 8 and 9 harnesses with an overflow line", () => {
		expect(stopConfirmMessage(many(1))).toBe("room 1 · claude 1");
		expect(stopConfirmMessage(many(8)).split("\n")).toHaveLength(8);
		const nine = stopConfirmMessage(many(9)).split("\n");
		expect(nine).toHaveLength(9);
		expect(nine[7]).toBe("room 8 · claude 8");
		expect(nine[8]).toBe("and 1 more");
	});
});

describe("daemonQuitStep", () => {
	it("option off: calls no daemon command", async () => {
		const d = deps({ enabled: vi.fn(() => false) });
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.status).not.toHaveBeenCalled();
		expect(d.stop).not.toHaveBeenCalled();
	});
	it("on, not connected: quits without stopping", async () => {
		const d = deps({ status: vi.fn().mockRejectedValue("not connected") });
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.stop).not.toHaveBeenCalled();
		expect(d.confirm).not.toHaveBeenCalled();
	});
	it("on, status never settles: quits after the bound without stopping", async () => {
		const d = deps({
			status: vi.fn(() => new Promise<DaemonStatus>(() => {})),
			delay: vi.fn((ms: number) =>
				ms === STATUS_TIMEOUT_MS ? Promise.resolve() : new Promise<void>(() => {}),
			),
		});
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(STATUS_TIMEOUT_MS);
		expect(d.stop).not.toHaveBeenCalled();
		expect(d.confirm).not.toHaveBeenCalled();
	});
	it("on, none running: stops the idle daemon without a confirm", async () => {
		const d = deps();
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.confirm).not.toHaveBeenCalled();
		expect(d.stop).toHaveBeenCalledWith("quit");
	});
	it("on, running: confirms with the exact wording, then stops", async () => {
		const d = deps({ status: vi.fn(async () => status(many(3))) });
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.confirm).toHaveBeenCalledWith({
			title: "Quit Skein and stop 3 harnesses?",
			message: "room 1 · claude 1\nroom 2 · claude 2\nroom 3 · claude 3",
			confirmLabel: "Quit and stop",
			cancelLabel: "Cancel",
		});
		expect(d.stop).toHaveBeenCalledWith("quit");
	});
	it("confirm cancelled: does not quit or stop", async () => {
		const d = deps({
			status: vi.fn(async () => status(many(2))),
			confirm: vi.fn(async () => false),
		});
		expect(await daemonQuitStep(d)).toBe(false);
		expect(d.stop).not.toHaveBeenCalled();
	});
	it("stop rejects: logs and quits anyway", async () => {
		const d = deps({ stop: vi.fn().mockRejectedValue("boom") });
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.log).toHaveBeenCalled();
	});
	it("stop times out: logs and quits anyway", async () => {
		const d = deps({
			stop: vi.fn(() => new Promise<never>(() => {})),
			delay: vi.fn(async () => {}),
		});
		expect(await daemonQuitStep(d)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(25_000);
		expect(d.log).toHaveBeenCalled();
	});
});
