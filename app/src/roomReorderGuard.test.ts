import { describe, expect, it } from "vitest";
import { asDaemonId } from "./daemonKeys.ts";
import type { HostPresence } from "./hosts/hostPresence.ts";
import { liveRoomOrder } from "./roomReorderGuard.ts";

const local = asDaemonId("local");
const host = asDaemonId("host");
const card = { kind: "offline", title: "", body: "", action: "none" } as const;
const presence =
	(p: HostPresence) =>
	(d: string): HostPresence | null =>
		d === host ? p : null;

describe("liveRoomOrder", () => {
	const dimmed = presence({ kind: "dimmed", card });
	it("passes the local daemon's order through unchanged", () => {
		const o = { daemon: local, roomIds: ["a", "b"] };
		expect(liveRoomOrder(o, local, dimmed)).toBe(o);
	});
	it("passes a live host's order through", () => {
		const o = { daemon: host, roomIds: ["a"] };
		expect(liveRoomOrder(o, host, presence({ kind: "live" }))).toBe(o);
	});
	it("refuses an offline daemon, a dragged offline room and no order", () => {
		expect(liveRoomOrder({ daemon: host, roomIds: ["a"] }, host, dimmed)).toBeNull();
		expect(liveRoomOrder({ daemon: local, roomIds: ["a"] }, host, dimmed)).toBeNull();
		expect(liveRoomOrder(null, null, dimmed)).toBeNull();
	});
});
