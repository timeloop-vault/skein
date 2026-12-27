import { describe, expect, it } from "vitest";
import type { DaemonState } from "../daemonState.ts";
import { buildOf, compareVersions, hostVersionRow, type VersionOrder } from "./hostVersion.ts";
import type { HostView } from "./types.ts";

const connected = (build: string): DaemonState => ({
	state: "connected",
	instanceId: "i",
	build,
	generation: 1,
});

const host = (over: Partial<HostView> = {}): HostView => ({
	daemonId: "d1",
	name: "box",
	address: "10.0.0.2",
	port: 7777,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled: true,
	state: connected("0.5.23"),
	...over,
});

describe("compareVersions", () => {
	it.each<[string, string, VersionOrder]>([
		["0.5.23", "0.5.23", "equal"],
		["0.5.23-dev+abc1234", "0.5.23-dev+abc1234", "equal"],
		["0.0.0-dev", "0.0.0-dev", "equal"],
		["0.5.9", "0.5.10", "older"],
		["0.5.10", "0.5.9", "newer"],
		["0.5.23", "0.6.0", "older"],
		["1.0.0", "0.9.9", "newer"],
		["0.6.0-beta.1", "0.6.0", "unknown"],
		["0.5.23", "0.6.0-beta.1", "unknown"],
		["0.5.23-dev+abc1234", "0.5.23", "unknown"],
		["garbage", "0.5.23", "unknown"],
		["", "0.5.23", "unknown"],
	])("%s against %s is %s", (h, a, want) => {
		expect(compareVersions(h, a)).toBe(want);
	});
});

describe("buildOf", () => {
	it("is the build only when connected", () => {
		expect(buildOf(connected("0.5.23"))).toBe("0.5.23");
		expect(buildOf({ state: "reconnecting" })).toBeNull();
		expect(buildOf(null)).toBeNull();
	});
});

describe("hostVersionRow", () => {
	it("has no notice when equal", () => {
		expect(hostVersionRow(host(), "0.5.23")).toEqual({ version: "0.5.23" });
	});

	it("has no notice without an app build", () => {
		expect(hostVersionRow(host(), null)).toEqual({ version: "0.5.23" });
	});

	it("gives the update command for an older host", () => {
		expect(hostVersionRow(host(), "0.6.0")).toEqual({
			version: "0.5.23",
			notice:
				"Older than this app (0.6.0). The host still works. To update it, run this on the host:",
			command: "skeind update",
		});
	});

	it("points to About for a newer host", () => {
		expect(hostVersionRow(host(), "0.5.1")).toEqual({
			version: "0.5.23",
			notice:
				"Newer than this app (0.5.1). The host still works. To match it, update Skein in Settings, About.",
		});
	});

	it("only says it differs when the order is unknown", () => {
		expect(hostVersionRow(host(), "0.6.0-beta.1")).toEqual({
			version: "0.5.23",
			notice: "Differs from this app (0.6.0-beta.1). The host still works.",
		});
	});

	it.each<[string, Partial<HostView>]>([
		["disabled", { enabled: false }],
		["without a connection", { state: null }],
		["reconnecting", { state: { state: "reconnecting" } }],
	])("is null for a host %s", (_name, over) => {
		expect(hostVersionRow(host(over), "0.6.0")).toBeNull();
	});
});
