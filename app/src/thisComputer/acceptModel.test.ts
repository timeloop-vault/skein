import { describe, expect, it } from "vitest";
import {
	acceptErrorText,
	type ListenerChange,
	rebindQuestion,
	stateLine,
	switchBlocked,
	turnOffConfirm,
	turnOffQuestion,
	turnOnConfirm,
	withoutPortError,
} from "./acceptModel.ts";
import { status } from "./testStatus.ts";
import type { AcceptStatus } from "./types.ts";

const device = (name: string, connections: number) => ({
	id: name,
	name,
	createdMs: 0,
	own: false,
	connections,
});

describe("acceptErrorText", () => {
	it("has a sentence for every code", () => {
		for (const code of [
			"local_only",
			"address_required",
			"invalid_address",
			"invalid_port",
			"set_by_start_command",
			"data_dir_not_private",
			"superseded",
		]) {
			expect(acceptErrorText(code)).not.toContain(code);
		}
		expect(acceptErrorText("invalid_workspace_root: not a folder")).toContain("(not a folder)");
		expect(acceptErrorText("save_failed: disk full")).toContain("(disk full)");
		expect(acceptErrorText("boom")).toContain("boom");
	});
});

describe("stateLine", () => {
	it("names each state", () => {
		expect(stateLine(status({ state: "off", enabled: false })).text).toBe("Off");
		expect(stateLine(status({ listening: "192.168.1.5:7443", connectedDevices: 1 }))).toMatchObject(
			{ text: "Listening on 192.168.1.5:7443", detail: "1 device connected" },
		);
		expect(stateLine(status({ state: "retrying", error: "in use" })).detail).toBe("in use");
		expect(stateLine(status({ state: "off", unsupported: "data_dir_not_private" })).detail).toBe(
			acceptErrorText("data_dir_not_private"),
		);
	});

	it("words a known listen error, on each system", () => {
		const detail = (error: string) =>
			stateLine(status({ state: "retrying", address: "10.0.0.5", port: 7443, error })).detail;
		for (const n of [98, 48, 10048]) {
			expect(detail(`cannot listen on 10.0.0.5:7443: in use (os error ${n})`)).toBe(
				"Port 7443 is already used by another program on this computer. Choose another port.",
			);
		}
		for (const n of [99, 49, 10049]) {
			expect(detail(`cannot listen on 10.0.0.5:7443: no address (os error ${n})`)).toBe(
				"This computer does not have the address 10.0.0.5 now, for example because the VPN is off.",
			);
		}
		expect(detail("denied (os error 13)")).toBe("denied (os error 13)");
		expect(detail("odd (os error 980)")).toBe("odd (os error 980)");
	});
});

describe("confirm questions", () => {
	it("says more for all addresses and on Windows", () => {
		const plain = turnOnConfirm({ address: "fd00::1", port: 7443, isWindows: false }).message;
		expect(plain).toContain("[fd00::1]:7443");
		expect(plain).not.toContain("every network");
		const all = turnOnConfirm({ address: "0.0.0.0", port: 7443, isWindows: true }).message;
		expect(all).toContain("every network");
		expect(all).toContain("may be blocked by Windows Firewall without any message");
	});

	it("names the connected devices, or counts them", () => {
		const named = turnOffConfirm([device("phone", 1), device("old", 0)], 1).message;
		expect(named).toContain("phone");
		expect(named).not.toContain("old");
		expect(turnOffConfirm(null, 2).message).toContain("2 connected devices");
	});

	it("does not trust an old count when turning off", () => {
		expect(turnOffQuestion(null, null)?.message).toContain("could not check");
		expect(turnOffQuestion(status(), null)).toBeNull();
		expect(turnOffQuestion(status({ connectedDevices: 2 }), null)?.message).toContain("2");
	});

	it("clears only the port error", () => {
		expect(withoutPortError(acceptErrorText("invalid_port"))).toBeNull();
		expect(withoutPortError("other")).toBe("other");
	});

	it("asks before a change only when it matters", () => {
		const ask = (over: Partial<AcceptStatus>, change: ListenerChange) =>
			rebindQuestion(status(over), status(over), null, change);
		expect(ask({}, { port: 1 })).toBeNull();
		expect(ask({ connectedDevices: 1 }, { port: 1 })).not.toBeNull();
		expect(ask({}, { address: "0.0.0.0" })).not.toBeNull();
		expect(ask({ enabled: false }, { address: "0.0.0.0" })).toBeNull();
	});

	it("names the connected devices before a change", () => {
		const s = status({ connectedDevices: 1 });
		const q = rebindQuestion(s, s, [device("phone", 1), device("old", 0)], { port: 1 });
		expect(q?.message).toContain("phone");
		expect(q?.message).not.toContain("old");
	});

	it("does not trust an old count when changing", () => {
		const q = rebindQuestion(null, status(), null, { port: 1 });
		expect(q?.message).toContain("could not check");
		expect(rebindQuestion(null, status({ enabled: false }), null, { port: 1 })).toBeNull();
	});
});

describe("switchBlocked", () => {
	it("needs an address to turn on, never to turn off", () => {
		expect(switchBlocked(status({ enabled: false }), "")).not.toBeNull();
		expect(switchBlocked(status({ enabled: true }), "")).toBeNull();
		expect(switchBlocked(status({ setByStartCommand: true }), "10.0.0.1")).not.toBeNull();
	});
});
