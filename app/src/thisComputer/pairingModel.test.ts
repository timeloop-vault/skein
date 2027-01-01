import { describe, expect, it } from "vitest";
import {
	countdownText,
	PAIRING_IDLE,
	type PairingAction,
	pairAddress,
	pairingBlockedText,
	pairingErrorText,
	pairingFocus,
	pairingReducer,
	usableAddresses,
} from "./pairingModel.ts";
import type { AcceptStatus } from "./types.ts";

const run = (...actions: PairingAction[]) => actions.reduce(pairingReducer, PAIRING_IDLE);
const opened = (seq: number, now = 0): PairingAction => ({
	type: "opened",
	seq,
	now,
	opened: { pairing: "skeinpair1.x", expiresMs: 300_000, keyHash: "h" },
});
const request: PairingAction = { type: "request", seq: 1 };

const status = (more: Partial<AcceptStatus>): AcceptStatus => ({
	enabled: true,
	port: 7443,
	state: "listening",
	setByStartCommand: false,
	workspaceRootSetByStartCommand: false,
	connectedDevices: 0,
	appConnected: true,
	...more,
});

describe("countdownText", () => {
	it("rounds up to whole seconds and never goes below zero", () => {
		expect(countdownText(300_000, 0)).toBe("Works once, for 5:00 more");
		expect(countdownText(9_001, 0)).toBe("Works once, for 0:10 more");
		expect(countdownText(0, 5_000)).toBe("Works once, for 0:00 more");
	});
});

describe("pairing phases", () => {
	it("opens, counts down and drops the string when it runs out", () => {
		expect(run(request, opened(1)).phase.kind).toBe("open");
		expect(run(request, opened(1), { type: "tick", now: 299_999 }).phase.kind).toBe("open");
		expect(run(request, opened(1), { type: "tick", now: 300_000 }).phase).toEqual({
			kind: "expired",
		});
		expect(run(request, opened(1, 300_000)).phase).toEqual({ kind: "expired" });
	});

	it("ignores the answer to an older or closed request", () => {
		const newer: PairingAction = { type: "request", seq: 2 };
		expect(run(request, newer, opened(1)).phase.kind).toBe("opening");
		expect(run(request, { type: "close" }, opened(1)).phase.kind).toBe("idle");
		expect(run(request, newer, { type: "failed", seq: 1, error: "x" }).phase.kind).toBe("opening");
	});

	it("shows who paired, only for a code that was shown", () => {
		const paired: PairingAction = { type: "paired", name: "Laptop" };
		expect(run(request, opened(1), paired).phase).toEqual({ kind: "paired", name: "Laptop" });
		expect(run(paired).phase.kind).toBe("idle");
		expect(run(request, paired).phase.kind).toBe("opening");
	});

	it("drops everything on close", () => {
		expect(run(request, opened(1), { type: "close" }).phase).toEqual({ kind: "idle" });
	});
});

describe("texts", () => {
	it("words the refused calls", () => {
		expect(pairingErrorText("not_listening")).toContain("not listening");
		expect(pairingErrorText("tls_identity_unavailable: no")).toContain("key");
		expect(pairingErrorText("boom")).toBe("Could not make a code (boom).");
	});

	it("blocks pairing unless listening", () => {
		expect(pairingBlockedText(status({}))).toBeNull();
		expect(pairingBlockedText(status({ state: "retrying" }))).toContain("not listening yet");
		expect(pairingBlockedText(status({ state: "off" }))).toContain("Turn on");
		expect(pairingBlockedText(null)).toContain("Turn on");
	});
});

describe("addresses", () => {
	it("gives the one address, or says all interfaces", () => {
		expect(pairAddress(status({ address: "10.0.0.2" }))).toEqual({
			all: false,
			address: "10.0.0.2",
		});
		expect(pairAddress(status({ listening: "[fd00::1]:7443" }))).toEqual({
			all: false,
			address: "fd00::1",
		});
		expect(pairAddress(status({ address: "0.0.0.0" }))).toEqual({ all: true, ipv4Only: true });
		expect(pairAddress(status({ address: "::" }))).toEqual({ all: true, ipv4Only: false });
	});

	it("leaves IPv6 out for an IPv4 listener and dedupes", () => {
		const found = [
			{ address: "10.0.0.2", interface: "a" },
			{ address: "10.0.0.2", interface: "b" },
			{ address: "fd00::1", interface: "a" },
		];
		expect(usableAddresses(found, true)).toEqual(["10.0.0.2"]);
		expect(usableAddresses(found, false)).toEqual(["10.0.0.2", "fd00::1"]);
	});
});

describe("pairingFocus", () => {
	it("follows the steps, Done and back", () => {
		expect(pairingFocus("opening", "open", true)).toBe("steps");
		expect(pairingFocus("open", "paired", true)).toBe("done");
		expect(pairingFocus("paired", "idle", true)).toBe("opener");
		expect(pairingFocus("open", "expired", true)).toBe("opener");
		expect(pairingFocus("opening", "failed", true)).toBe("opener");
		expect(pairingFocus("open", "open", true)).toBeNull();
		expect(pairingFocus("idle", "opening", true)).toBeNull();
		expect(pairingFocus("open", "paired", false)).toBeNull();
	});
});
