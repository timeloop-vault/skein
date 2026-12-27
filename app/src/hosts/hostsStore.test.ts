import { describe, expect, it, vi } from "vitest";
import type { DaemonStatePayload } from "../daemonState.ts";
import { createHostsStore } from "./hostsStore.ts";
import type { HostView } from "./types.ts";

const host: HostView = {
	daemonId: "h1",
	name: "Box",
	address: "box.local",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "d",
	enabled: true,
	state: null,
};

function setup(list: () => Promise<HostView[]>) {
	let changed: () => void = () => {};
	let state: (p: DaemonStatePayload) => void = () => {};
	const unlistenChanged = vi.fn();
	const unlistenState = vi.fn();
	const store = createHostsStore({
		list,
		listenChanged: async (cb) => {
			changed = cb;
			return unlistenChanged;
		},
		listenState: async (cb) => {
			state = cb;
			return unlistenState;
		},
	});
	return {
		store,
		changed: () => changed(),
		state: (p: DaemonStatePayload) => state(p),
		unlistenChanged,
		unlistenState,
	};
}
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("hostsStore", () => {
	it("is unknown until the first list, then follows events", async () => {
		const s = setup(async () => [host]);
		expect(s.store.getSnapshot().known).toBe(false);
		const un = s.store.subscribe(() => {});
		await tick();
		expect(s.store.getSnapshot()).toMatchObject({ known: true, hosts: [host] });
		s.state({
			state: "connected",
			instanceId: "i",
			build: "b",
			generation: 1,
			daemonId: "h1",
			isLocal: false,
		});
		expect(s.store.getSnapshot().hosts[0]?.state).toMatchObject({ state: "connected" });
		un();
		expect(s.unlistenChanged).toHaveBeenCalled();
		expect(s.unlistenState).toHaveBeenCalled();
	});

	it("one start for any number of subscribers, and a failed list keeps what it had", async () => {
		const list = vi.fn().mockResolvedValueOnce([host]).mockRejectedValueOnce({
			code: "store_failed",
			message: "nope",
		});
		const s = setup(list);
		const a = s.store.subscribe(() => {});
		const b = s.store.subscribe(() => {});
		await tick();
		expect(list).toHaveBeenCalledTimes(1);
		s.changed();
		await tick();
		const snap = s.store.getSnapshot();
		expect(snap.hosts).toEqual([host]);
		expect(snap.loadError).not.toBeNull();
		a();
		b();
	});

	it("upsert and remove edit the snapshot", () => {
		const s = setup(async () => []);
		s.store.upsert(host);
		s.store.upsert({ ...host, name: "New" });
		expect(s.store.getSnapshot().hosts.map((h) => h.name)).toEqual(["New"]);
		s.store.remove("h1");
		expect(s.store.getSnapshot().hosts).toEqual([]);
	});
});
