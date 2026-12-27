import { describe, expect, it } from "vitest";
import {
	effectiveTarget,
	LOCAL_LABEL,
	showHostSelect,
	targetName,
	targetOptions,
} from "./settingsTarget.ts";
import type { HostView } from "./types.ts";

const connected = { state: "connected", instanceId: "i", build: "b", generation: 1 } as const;

const host = (over: Partial<HostView> = {}): HostView => ({
	daemonId: "d1",
	name: "box",
	address: "10.0.0.2",
	port: 7777,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled: true,
	state: connected,
	...over,
});

describe("showHostSelect", () => {
	it("needs at least one enabled host", () => {
		expect(showHostSelect([])).toBe(false);
		expect(showHostSelect([host({ enabled: false, state: null })])).toBe(false);
		expect(showHostSelect([host({ state: null })])).toBe(true);
	});
});

describe("targetOptions", () => {
	it("lists this computer first, then enabled hosts in order", () => {
		const opts = targetOptions([
			host({ daemonId: "b", name: "second" }),
			host({ daemonId: "off", name: "gone", enabled: false, state: null }),
			host({ daemonId: "a", name: "first" }),
		]);
		expect(opts.map((o) => o.label)).toEqual([LOCAL_LABEL, "second", "first"]);
		expect(opts[0]?.daemonId).toBeNull();
		expect(opts.every((o) => !o.disabled)).toBe(true);
	});
	it("disables a host that is not connected, with a reason", () => {
		const opts = targetOptions([
			host({ daemonId: "a", state: null }),
			host({ daemonId: "b", state: { state: "reconnecting" } }),
			host({ daemonId: "c", state: { state: "failed", message: "x" } }),
		]);
		expect(opts[1]).toMatchObject({ disabled: true, reason: "not connected" });
		expect(opts[2]).toMatchObject({ disabled: true, reason: "reconnecting" });
		expect(opts[3]).toMatchObject({ disabled: true, reason: "offline" });
	});
});

describe("effectiveTarget", () => {
	it("keeps a connected, enabled selection", () => {
		expect(effectiveTarget([host()], "d1")).toBe("d1");
	});
	it("is local with no selection", () => {
		expect(effectiveTarget([host()], null)).toBeNull();
	});
	it("falls back to local when the host vanishes, is disabled or drops", () => {
		expect(effectiveTarget([], "d1")).toBeNull();
		expect(effectiveTarget([host({ enabled: false })], "d1")).toBeNull();
		expect(effectiveTarget([host({ state: { state: "reconnecting" } })], "d1")).toBeNull();
		expect(effectiveTarget([host({ state: null })], "d1")).toBeNull();
	});
});

describe("targetName", () => {
	it("names the host, else this computer", () => {
		expect(targetName([host()], "d1")).toBe("box");
		expect(targetName([host()], null)).toBe(LOCAL_LABEL);
		expect(targetName([], "d1")).toBe(LOCAL_LABEL);
	});
});
