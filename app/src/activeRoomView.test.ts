import { describe, expect, it } from "vitest";
import { activeRoomView } from "./activeRoomView.ts";
import { asDaemonId } from "./daemonKeys.ts";
import type { HostPresence } from "./hosts/hostPresence.ts";

const local = asDaemonId("local");
const host = asDaemonId("host");
const connecting = { kind: "hidden" } as HostPresence;
const live = { kind: "live" } as HostPresence;
const presence = (p: HostPresence) => (d: typeof host) => (d === host ? p : null);

describe("activeRoomView", () => {
	it("renders nothing without a room", () => {
		expect(activeRoomView(undefined, undefined, presence(live))).toBe("blank");
	});
	it("renders the shell for a room with an active harness", () => {
		expect(activeRoomView({ daemon: local }, {}, presence(live))).toBe("shell");
	});
	it("renders the shell for a stub room of a host that is not connected", () => {
		expect(activeRoomView({ daemon: host }, undefined, presence(connecting))).toBe("shell");
	});
	it("keeps rendering nothing for a harness-less room that is not a stub", () => {
		expect(activeRoomView({ daemon: local }, undefined, presence(connecting))).toBe("blank");
		expect(activeRoomView({ daemon: host }, undefined, presence(live))).toBe("blank");
	});
});
