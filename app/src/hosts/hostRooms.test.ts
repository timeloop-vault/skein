import { describe, expect, it } from "vitest";
import type { DaemonState } from "../daemonState.ts";
import { decideHostRooms } from "./hostRooms.ts";
import type { HostView } from "./types.ts";

const host = (state: DaemonState | null, over: Partial<HostView> = {}, id = "h1"): HostView => ({
	daemonId: id,
	name: "Box",
	address: "box.local",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled: true,
	state,
	...over,
});
const connected = (generation: number, instanceId = "i1"): DaemonState => ({
	state: "connected",
	instanceId,
	build: "b",
	generation,
});
const kinds = (a: ReturnType<typeof decideHostRooms>) => a.map((x) => `${x.daemon}:${x.kind}`);

describe("decideHostRooms", () => {
	it("walks one host through its life", () => {
		const steps: { next: HostView[]; want: string[] }[] = [
			{ next: [host(null, { enabled: false })], want: [] }, // known but disabled
			{ next: [host(null)], want: ["h1:stub"] }, // enabled, not connected yet
			{ next: [host({ state: "connecting" })], want: [] }, // still dimmed
			{ next: [host(connected(1))], want: ["h1:load"] },
			{ next: [host(connected(1), { name: "Renamed" })], want: [] }, // nothing relevant
			{ next: [host({ state: "reconnecting" })], want: ["h1:stub"] },
			{ next: [host({ state: "failed", message: "x" })], want: [] },
			{ next: [host(connected(2))], want: ["h1:load"] },
			{ next: [host(connected(3))], want: ["h1:load"] }, // reconnect = new generation
			{ next: [host(connected(3, "i2"))], want: ["h1:load"] }, // replaced daemon process
			{
				next: [host({ state: "refused", reason: "revoked", message: "m" })],
				want: ["h1:stub"],
			},
			{ next: [host(null, { enabled: false })], want: ["h1:drop"] },
			{ next: [host(null)], want: ["h1:stub"] }, // enabled again
			{ next: [], want: ["h1:forget"] },
		];
		let prev: HostView[] | null = null;
		for (const { next, want } of steps) {
			expect(kinds(decideHostRooms(prev, next))).toEqual(want);
			prev = next;
		}
	});

	it("at boot an enabled host gets stubs or a load, a disabled one nothing", () => {
		const list = [
			host(null, {}, "a"),
			host(connected(1), {}, "b"),
			host(null, { enabled: false }, "c"),
		];
		expect(kinds(decideHostRooms(null, list))).toEqual(["a:stub", "b:load"]);
	});

	it("a refused host with a new reason stays on its stubs", () => {
		const a = host({ state: "refused", reason: "revoked", message: "m" });
		const b = host({ state: "refused", reason: "keyMismatch", message: "m" });
		expect(decideHostRooms([a], [b])).toEqual([]);
	});

	it("decides per host and ignores ids it cannot key", () => {
		const prev = [host(connected(1), {}, "a"), host(null, {}, "b")];
		const next = [host(connected(2), {}, "a"), host(null, {}, "b"), host(null, {}, "bad/id")];
		expect(kinds(decideHostRooms(prev, next))).toEqual(["a:load"]);
	});
});
