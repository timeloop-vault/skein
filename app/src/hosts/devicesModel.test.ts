import { describe, expect, it } from "vitest";
import {
	deviceRowText,
	revokeConfirmText,
	revokeRejectionExpected,
	showDevices,
	sortDevices,
} from "./devicesModel.ts";
import type { DeviceEntry, HostView } from "./types.ts";

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0);
const dev = (o: Partial<DeviceEntry> & { id: string }): DeviceEntry => ({
	name: o.id,
	createdMs: Date.UTC(2026, 0, 2),
	own: false,
	connections: 0,
	...o,
});
const host = (o: Partial<HostView>): HostView => ({
	daemonId: "d",
	name: "h",
	address: "a",
	port: 1,
	keyHash: "k",
	revokePending: false,
	deviceId: "x",
	enabled: true,
	state: null,
	...o,
});

describe("sortDevices", () => {
	it("own first, active by last use, revoked last", () => {
		const out = sortDevices([
			dev({ id: "rev", revokedMs: 1, lastUsedMs: 999 }),
			dev({ id: "never" }),
			dev({ id: "old", lastUsedMs: 10 }),
			dev({ id: "me", own: true, lastUsedMs: 1 }),
			dev({ id: "new", lastUsedMs: 50 }),
		]);
		expect(out.map((d) => d.id)).toEqual(["me", "new", "old", "never", "rev"]);
	});
});

describe("deviceRowText", () => {
	it("active device", () => {
		const t = deviceRowText(
			dev({ id: "a", lastUsedMs: NOW - 3 * 3600_000, expiresMs: NOW + 86_400_000, connections: 2 }),
			NOW,
		);
		expect(t).toMatchObject({
			created: "Paired 2026-01-02",
			lastUsed: "Last used 3h ago",
			expiry: "Expires 2026-12-21",
			connections: "2 connections",
			canRevoke: true,
		});
		expect(t.revoked).toBeUndefined();
	});
	it("never used, one connection, expired", () => {
		const t = deviceRowText(dev({ id: "a", expiresMs: NOW - 1000, connections: 1 }), NOW);
		expect(t.lastUsed).toBe("Last used never");
		expect(t.expiry).toBe("Expired 2026-12-20");
		expect(t.connections).toBe("1 connection");
	});
	it.each([
		["app", "Skein app"],
		["cli", "Command line"],
		["daemon", "Linked computer"],
		["tray", "Tray"],
		["toaster", undefined],
		[undefined, undefined],
	])("kind %s reads %s", (kind, text) => {
		const d = dev({ id: "a", ...(kind === undefined ? {} : { kind }) });
		expect(deviceRowText(d, NOW).kind).toBe(text);
	});
	it("revoked has no revoke button", () => {
		const t = deviceRowText(dev({ id: "a", revokedMs: NOW }), NOW);
		expect(t.revoked).toBe("Revoked 2026-12-20");
		expect(t.canRevoke).toBe(false);
	});
});

describe("revokeConfirmText", () => {
	it("differs for the own device", () => {
		expect(revokeConfirmText(dev({ id: "a", own: true }))).toContain("paired again");
		expect(revokeConfirmText(dev({ id: "a", own: true }))).toContain("new pairing string");
		expect(revokeConfirmText(dev({ id: "a", name: "Laptop" }))).toContain("Laptop");
	});
});

describe("revokeRejectionExpected", () => {
	it.each([
		[true, true],
		[false, false],
	])("own=%s -> expected=%s", (own, expected) => {
		expect(revokeRejectionExpected({ own })).toBe(expected);
	});
});

describe("showDevices", () => {
	it("only while connected", () => {
		expect(showDevices(host({ state: { state: "reconnecting" } as HostView["state"] }))).toBe(
			false,
		);
		expect(showDevices(host({ state: { state: "connected" } as HostView["state"] }))).toBe(true);
		expect(showDevices(host({ state: null }))).toBe(false);
		expect(
			showDevices(host({ enabled: false, state: { state: "connected" } as HostView["state"] })),
		).toBe(false);
	});
});
