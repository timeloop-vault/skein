import { describe, expect, it } from "vitest";
import { agentApiRow, daemonArg, hostNameRow, runningRow } from "./statusModel.ts";

const ok = <T>(value: T) => ({ ok: true as const, value });
const fail = (error: string) => ({ ok: false as const, error });

describe("statusModel", () => {
	it("passes no daemon for the local target", () => {
		expect(daemonArg("local")).toBeUndefined();
		expect(daemonArg("abc")).toBe("abc");
	});
	it("shows the host name, or a dash when missing", () => {
		expect(hostNameRow(ok({ pid: 1, hostName: "box", running: [] }))).toEqual({ value: "box" });
		expect(hostNameRow(ok({ pid: 1, running: [] }))).toEqual({ value: "—" });
		expect(hostNameRow(fail("nope"))).toEqual({ value: "—", error: "nope" });
	});
	it("reports the agent API as listening or down", () => {
		expect(agentApiRow(ok({ port: 5, error: null }))).toEqual({ value: "listening", up: true });
		expect(agentApiRow(ok({ port: null, error: "bind failed" }))).toEqual({
			value: "down",
			up: false,
			error: "bind failed",
		});
		expect(agentApiRow(ok({ port: null, error: null })).error).toBe("unknown reason");
		expect(agentApiRow(fail("gone"))).toEqual({ value: "—", error: "gone" });
	});
	it("counts running harnesses", () => {
		const h = { harnessId: "h", roomId: "r", roomName: "n", harnessName: "c", kind: "claude" };
		expect(runningRow(ok({ pid: 1, running: [h, h] }))).toEqual({ value: "2" });
		expect(runningRow(ok({ pid: 1, running: [] }))).toEqual({ value: "0" });
		expect(runningRow(fail("x")).error).toBe("x");
	});
});
