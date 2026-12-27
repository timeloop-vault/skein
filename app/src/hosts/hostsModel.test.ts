import { describe, expect, it } from "vitest";
import type { DaemonStatePayload } from "../daemonState.ts";
import {
	applyDaemonState,
	canSubmitPair,
	hostStatus,
	keepsPairingString,
	looksLikePairingString,
	validateAddress,
	validatePort,
} from "./hostsModel.ts";
import { HOST_ERROR_CODES, type HostView } from "./types.ts";

const host = (over: Partial<HostView> = {}): HostView => ({
	daemonId: "d1",
	name: "box",
	address: "10.0.0.2",
	port: 7777,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled: true,
	state: null,
	...over,
});

describe("validators", () => {
	it("address", () => {
		expect(validateAddress("10.0.0.2")).toBeNull();
		expect(validateAddress("  box.local ")).toBeNull();
		expect(validateAddress("")).not.toBeNull();
		expect(validateAddress("a b")).not.toBeNull();
		expect(validateAddress("https://x")).not.toBeNull();
	});
	it("port", () => {
		expect(validatePort("7777")).toEqual({ port: 7777 });
		expect(validatePort(" 1 ")).toEqual({ port: 1 });
		expect(validatePort("65535")).toEqual({ port: 65535 });
		for (const bad of ["", "0", "65536", "-1", "1.5", "abc"]) {
			expect(validatePort(bad)).toHaveProperty("error");
		}
	});
	it("pairing string shape", () => {
		expect(looksLikePairingString(" skeinpair1.abc.def ")).toBe(true);
		for (const bad of [
			"",
			"skeinpair1.abc",
			"skeinpair2.a.b",
			"skeinpair1..b",
			"skeinpair1.a.",
			"a.b.c.d",
		]) {
			expect(looksLikePairingString(bad)).toBe(false);
		}
	});
	it("canSubmitPair", () => {
		const f = { address: "h", port: "1", pairingString: "skeinpair1.a.b", deviceName: "me" };
		expect(canSubmitPair(f)).toBe(true);
		expect(canSubmitPair({ ...f, deviceName: " " })).toBe(false);
		expect(canSubmitPair({ ...f, port: "0" })).toBe(false);
		expect(canSubmitPair({ ...f, pairingString: "x" })).toBe(false);
		expect(canSubmitPair({ ...f, address: "" })).toBe(false);
	});
});

describe("applyDaemonState", () => {
	const hosts = [host()];
	const ev = (over: Partial<DaemonStatePayload>): DaemonStatePayload =>
		({ state: "connecting", daemonId: "d1", isLocal: false, ...over }) as DaemonStatePayload;
	it("ignores local and unknown", () => {
		expect(applyDaemonState(hosts, ev({ isLocal: true }))).toBe(hosts);
		expect(applyDaemonState(hosts, ev({ daemonId: "zz" }))).toBe(hosts);
		expect(applyDaemonState(hosts, ev({ daemonId: null }))).toBe(hosts);
	});
	it("applies to the matching host without identity fields", () => {
		const out = applyDaemonState(hosts, ev({}));
		expect(out).not.toBe(hosts);
		expect(out[0]?.state).toEqual({ state: "connecting" });
	});
	it("returns the same array when unchanged", () => {
		const once = applyDaemonState(hosts, ev({}));
		expect(applyDaemonState(once, ev({}))).toBe(once);
	});
});

describe("hostStatus", () => {
	const st = (state: HostView["state"]) => hostStatus(host({ state }));
	it("disabled wins", () => {
		expect(hostStatus(host({ enabled: false, state: { state: "connecting" } })).tone).toBe("off");
	});
	it("busy and ok", () => {
		expect(st({ state: "connecting" }).tone).toBe("busy");
		expect(st({ state: "reconnecting" }).tone).toBe("busy");
		expect(st({ state: "connected", instanceId: "i", build: "b", generation: 1 }).tone).toBe("ok");
	});
	it("failed shows the message", () => {
		const s = st({ state: "failed", message: "refused" });
		expect(s.detail).toContain("refused");
		expect(s.action).toBe("retry");
	});
	it("protocol mismatch says which side is old", () => {
		expect(st({ state: "mismatch", kind: "protocol", daemon: "13", app: "14" }).detail).toContain(
			"skeind update",
		);
		expect(st({ state: "mismatch", kind: "protocol", daemon: "15", app: "14" }).detail).toContain(
			"newer",
		);
	});
	it("refused reasons", () => {
		const r = (
			reason:
				| "revoked"
				| "expired"
				| "unauthorized"
				| "keyMismatch"
				| "deviceLimit"
				| "wrongDaemon"
				| "noToken"
				| "tlsSetup",
		) => st({ state: "refused", reason, message: "m" }).action;
		for (const x of [
			"revoked",
			"expired",
			"unauthorized",
			"keyMismatch",
			"noToken",
			"wrongDaemon",
		] as const) {
			expect(r(x)).toBe("repair");
		}
		expect(r("deviceLimit")).toBe("retry");
		expect(r("tlsSetup")).toBe("retry");
	});

	it("tlsSetup asks for a restart or update, not a new pairing", () => {
		const s = st({ state: "refused", reason: "tlsSetup", message: "m" });
		expect(s.label).toBe("refused");
		expect(s.tone).toBe("warn");
		expect(s.detail).toContain("Restart or update Skein");
		expect(s.detail).not.toMatch(/pair/i);
	});

	it("deviceLimit names the per-device connection cap, not a revoke", () => {
		const s = st({ state: "refused", reason: "deviceLimit", message: "m" });
		expect(s.detail).toContain("connections");
		expect(s.detail).not.toMatch(/revoke/i);
	});
});

describe("keepsPairingString", () => {
	const kept = [
		"invalid_address",
		"invalid_port",
		"invalid_pairing_string",
		"invalid_name",
		"no_keychain",
		"key_mismatch",
		"rate_limited",
		"unreachable",
	];
	it.each(HOST_ERROR_CODES)("%s", (code) => {
		expect(keepsPairingString(code)).toBe(kept.includes(code));
	});
	it("clears on an unknown code", () => {
		expect(keepsPairingString("brand_new")).toBe(false);
	});
});
