import { describe, expect, it, vi } from "vitest";
import { createDaemonStateStore } from "../daemonState.ts";
import { ACCEPT_POLL_MS, createAcceptStore, onDaemonConnected } from "./acceptStore.ts";
import { status } from "./testStatus.ts";
import type { AcceptStatus } from "./types.ts";

const flush = () => new Promise((r) => setTimeout(r, 0));

function rig() {
	const reads: { resolve: (s: AcceptStatus) => void; reject: (e: unknown) => void }[] = [];
	const unlisten = vi.fn();
	const cancel = vi.fn();
	let changed = (): void => {};
	let connected = (): void => {};
	let tick = (): void => {};
	const every = vi.fn((_ms: number, cb: () => void) => {
		tick = cb;
		return cancel;
	});
	const write = vi.fn(async () => status({ state: "off" }));
	const store = createAcceptStore({
		read: () => new Promise((resolve, reject) => reads.push({ resolve, reject })),
		write,
		listenChanged: async (cb) => {
			changed = cb;
			return unlisten;
		},
		listenConnected: (cb) => {
			connected = cb;
			return unlisten;
		},
		every,
	});
	const answer = async (i: number, s: AcceptStatus) => {
		reads[i]?.resolve(s);
		await flush();
	};
	return {
		store,
		reads,
		answer,
		unlisten,
		cancel,
		every,
		changed: () => changed(),
		connected: () => connected(),
		tick: () => tick(),
	};
}

describe("accept store", () => {
	it("reads on start, on accept-changed and on reconnect", async () => {
		const r = rig();
		r.store.subscribe(() => {});
		await flush();
		expect(r.reads).toHaveLength(1);
		r.changed();
		r.connected();
		expect(r.reads).toHaveLength(3);
	});

	it("lets the latest read win and keeps the status when one fails", async () => {
		const r = rig();
		r.store.subscribe(() => {});
		await flush();
		r.changed();
		await r.answer(1, status({ connectedDevices: 2 }));
		await r.answer(0, status({ connectedDevices: 9 }));
		expect(r.store.getSnapshot()?.connectedDevices).toBe(2);
		vi.spyOn(console, "warn").mockImplementationOnce(() => {});
		const failed = r.store.reload();
		r.reads[2]?.reject("unavailable");
		await expect(failed).resolves.toBe(false);
		expect(r.store.getSnapshot()?.connectedDevices).toBe(2);
	});

	it("polls only while not off", async () => {
		const r = rig();
		r.store.subscribe(() => {});
		await flush();
		await r.answer(0, status({ state: "off" }));
		expect(r.every).not.toHaveBeenCalled();
		r.changed();
		await r.answer(1, status({ state: "retrying" }));
		expect(r.every).toHaveBeenCalledExactlyOnceWith(ACCEPT_POLL_MS, expect.any(Function));
		r.tick();
		expect(r.reads).toHaveLength(3);
		await r.answer(2, status({ state: "off" }));
		expect(r.cancel).toHaveBeenCalledOnce();
	});

	it("applies a change's answer over a read still under way", async () => {
		const r = rig();
		r.store.subscribe(() => {});
		await flush();
		await r.store.change({ enabled: false });
		await r.answer(0, status({ state: "listening" }));
		expect(r.store.getSnapshot()?.state).toBe("off");
	});

	it("stops its listeners and the poll with the last subscriber", async () => {
		const r = rig();
		const off = r.store.subscribe(() => {});
		await flush();
		await r.answer(0, status());
		off();
		expect(r.unlisten).toHaveBeenCalledTimes(2);
		expect(r.cancel).toHaveBeenCalledOnce();
	});
});

describe("onDaemonConnected", () => {
	it("fires for each new connection only", () => {
		const daemon = createDaemonStateStore();
		const cb = vi.fn();
		onDaemonConnected(daemon, cb);
		const connected = (generation: number) =>
			daemon.event({ state: "connected", instanceId: "i", build: "b", generation });
		connected(1);
		connected(1);
		daemon.event({ state: "reconnecting" });
		connected(2);
		expect(cb).toHaveBeenCalledTimes(2);
	});
});
