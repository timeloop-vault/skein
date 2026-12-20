import { describe, expect, it, vi } from "vitest";
import type { PlanUsage } from "./planUsage.ts";
import { createPlanUsageMirror, isRemoteState } from "./planUsageMirror.ts";

describe("isRemoteState", () => {
	it("only an explicit isLocal false is remote", () => {
		expect(isRemoteState({ isLocal: false, daemonId: "r" })).toBe(true);
		expect(isRemoteState({ isLocal: true, daemonId: "l" })).toBe(false);
		expect(isRemoteState({})).toBe(false);
	});
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("./frontendLog.ts", () => ({ logToRust: vi.fn() }));

const usage = (reportedAtMs: number, percent = 10): PlanUsage => ({
	reportedAtMs,
	windows: [{ key: "seven_day", usedPercentage: percent }],
});

describe("createPlanUsageMirror", () => {
	it("starts null", () => {
		expect(createPlanUsageMirror().get()).toBeNull();
	});
	it("a newer report wins and an older one is ignored", () => {
		const m = createPlanUsageMirror();
		m.set(usage(100, 10));
		m.set(usage(50, 99));
		expect(m.get()?.windows[0]?.usedPercentage).toBe(10);
		m.set(usage(200, 30));
		expect(m.get()?.windows[0]?.usedPercentage).toBe(30);
	});
	it("replace overwrites with null or an older report and notifies", () => {
		const m = createPlanUsageMirror();
		const cb = vi.fn();
		m.subscribe(cb);
		m.set(usage(200, 10));
		m.replace(usage(100, 50));
		expect(m.get()?.reportedAtMs).toBe(100);
		m.replace(null);
		expect(m.get()).toBeNull();
		expect(cb).toHaveBeenCalledTimes(3);
	});
	it("notifies subscribers, not after unsubscribe or for an ignored report", () => {
		const m = createPlanUsageMirror();
		const cb = vi.fn();
		const off = m.subscribe(cb);
		m.set(usage(100));
		expect(cb).toHaveBeenCalledTimes(1);
		m.set(usage(10));
		expect(cb).toHaveBeenCalledTimes(1);
		off();
		m.set(usage(300));
		expect(cb).toHaveBeenCalledTimes(1);
	});
});
