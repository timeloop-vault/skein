import { describe, expect, it } from "vitest";
import type { DaemonState } from "../daemonState.ts";
import { isOfflineDaemon } from "./offlineRoom.ts";
import { presenceWithLoad } from "./presenceWithLoad.ts";
import type { HostView } from "./types.ts";

const connected: DaemonState = { state: "connected", instanceId: "i", build: "b", generation: 1 };
const host = (state: DaemonState | null, enabled = true): HostView => ({
	daemonId: "d1",
	name: "build box",
	address: "10.0.0.2",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled,
	state,
});

describe("presenceWithLoad", () => {
	it("a connected host is live once its rooms are loaded", () => {
		expect(presenceWithLoad(host(connected), true)).toEqual({ kind: "live" });
	});

	it("a connected host with no load yet is a dimmed connecting card, so its stubs never read as live", () => {
		const p = presenceWithLoad(host(connected), false);
		expect(p.kind).toBe("dimmed");
		if (p.kind === "dimmed") {
			expect(p.card.kind).toBe("connecting");
			expect(p.card.action).toBe("none");
		}
	});

	it("an offline room rule built on it refuses the unloaded host", () => {
		const presenceOf = (loaded: boolean) => () => presenceWithLoad(host(connected), loaded);
		expect(isOfflineDaemon("d1" as never, presenceOf(false))).toBe(true);
		expect(isOfflineDaemon("d1" as never, presenceOf(true))).toBe(false);
	});

	it("leaves every other presence as it is, loaded or not", () => {
		expect(presenceWithLoad(host(null, false), false)).toEqual({ kind: "hidden" });
		const failed = presenceWithLoad(host({ state: "failed", message: "x" }), true);
		expect(failed.kind).toBe("dimmed");
	});
});
