import { describe, expect, it, vi } from "vitest";
import type { DaemonState } from "../daemonState.ts";
import type { HostsSnapshot } from "./hostsStore.ts";
import { createPeerLinksStore } from "./peerLinksStore.ts";
import type { HostView, PeerEntry, PeerList } from "./types.ts";

const connected = (generation: number): DaemonState => ({
	state: "connected",
	instanceId: "i",
	build: "x",
	generation,
});

const host = (id: string, state: DaemonState | null = connected(1)): HostView => ({
	daemonId: id,
	name: id,
	address: "box.local",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "d",
	enabled: true,
	state,
});

const entry = (daemonId: string): PeerEntry => ({
	daemonId,
	label: daemonId,
	direction: "dialed",
	state: "live",
	roomsAllowed: false,
	changedMs: 1,
});

const tick = () => new Promise((r) => setTimeout(r, 0));

function source<T>(initial: T) {
	let value = initial;
	const subs = new Set<() => void>();
	return {
		getSnapshot: () => value,
		subscribe(cb: () => void) {
			subs.add(cb);
			return () => {
				subs.delete(cb);
			};
		},
		set(next: T) {
			value = next;
			for (const cb of subs) cb();
		},
		size: () => subs.size,
	};
}

function setup(opts: { hosts?: HostView[]; localId?: string | null } = {}) {
	const calls: {
		daemon: string | undefined;
		ok: (...ids: string[]) => void;
		fail: (e: string) => void;
	}[] = [];
	const hosts = source<HostsSnapshot>({ hosts: opts.hosts ?? [], loadError: null, known: true });
	const local = source<{ state: DaemonState | null }>({ state: connected(1) });
	let localId = opts.localId === undefined ? "a" : opts.localId;
	let changed: (p: unknown) => void = () => {};
	const unlisten = vi.fn();
	const store = createPeerLinksStore({
		list: (daemon) =>
			new Promise<PeerList>((resolve, reject) => {
				calls.push({
					daemon,
					ok: (...ids) => resolve({ peers: ids.map(entry) }),
					fail: reject,
				});
			}),
		listenChanged: async (cb) => {
			changed = cb;
			return unlisten;
		},
		hosts,
		local,
		localId: () => localId,
	});
	return {
		store,
		calls,
		hosts,
		local,
		unlisten,
		setLocalId: (id: string) => {
			localId = id;
		},
		setHosts: (...list: HostView[]) => hosts.set({ hosts: list, loadError: null, known: true }),
		event: (daemon: string) => changed({ daemon, daemonId: "x", label: "X", change: "linked" }),
		junk: () => changed({ nope: true }),
		asked: () => calls.map((c) => c.daemon),
		ids: (daemon?: string) => {
			const s = store.getSnapshot();
			const l = daemon === undefined ? s.local : s.hosts[daemon];
			return l?.peers.map((p) => p.daemonId);
		},
	};
}

/** Subscribed, with every first load answered empty. */
async function started(opts: Parameters<typeof setup>[0] = {}) {
	const s = setup(opts);
	const un = s.store.subscribe(() => {});
	for (const c of s.calls) c.ok();
	await tick();
	s.calls.length = 0;
	return { ...s, un };
}

describe("peerLinksStore loading", () => {
	it("loads nothing before the first subscribe, then this computer and connected hosts", async () => {
		const s = setup({ hosts: [host("b"), host("c", { state: "connecting" })] });
		expect(s.calls).toHaveLength(0);
		s.store.subscribe(() => {});
		s.store.subscribe(() => {});
		expect(s.asked()).toEqual([undefined, "b"]);
		expect(s.store.getSnapshot().local).toMatchObject({ loading: true, known: false });
		s.calls[0]?.ok("b");
		s.calls[1]?.ok("a");
		await tick();
		expect(s.store.getSnapshot()).toMatchObject({ localId: "a" });
		expect(s.store.getSnapshot().local).toMatchObject({ loading: false, known: true });
		expect(s.ids()).toEqual(["b"]);
		expect(s.ids("b")).toEqual(["a"]);
		expect(s.store.getSnapshot().hosts.c).toBeUndefined();
	});

	it("keeps an error per daemon without wiping data, and clears it on success", async () => {
		const s = await started({ hosts: [host("b")] });
		s.store.reload();
		s.calls[0]?.ok("b");
		await tick();
		s.store.reload();
		s.store.reload("b");
		s.calls[1]?.fail("boom");
		s.calls[2]?.ok("a");
		await tick();
		expect(s.store.getSnapshot().local).toMatchObject({ error: "boom", known: true });
		expect(s.ids()).toEqual(["b"]);
		expect(s.ids("b")).toEqual(["a"]);
		expect(s.store.getSnapshot().hosts.b?.error).toBeNull();
		s.store.reload();
		s.calls[3]?.ok();
		await tick();
		expect(s.store.getSnapshot().local.error).toBeNull();
	});

	it("has one load in flight and one queued per daemon", async () => {
		const s = await started({ hosts: [host("b")] });
		s.event("a");
		s.event("a");
		s.event("a");
		s.event("b");
		expect(s.asked()).toEqual([undefined, "b"]);
		s.calls[0]?.ok("old");
		await tick();
		expect(s.asked()).toEqual([undefined, "b", undefined]);
		s.calls[2]?.ok("new");
		await tick();
		expect(s.ids()).toEqual(["new"]);
		expect(s.calls).toHaveLength(3);
	});
});

describe("peerLinksStore events and connections", () => {
	it("reloads the sender's list only", async () => {
		const s = await started({ hosts: [host("b")] });
		s.event("a");
		s.event("b");
		s.event("zzz");
		s.junk();
		expect(s.asked()).toEqual([undefined, "b"]);
	});

	it("reloads this computer while its id is unknown", async () => {
		const s = await started({ localId: null });
		s.event("zzz");
		expect(s.asked()).toEqual([undefined]);
	});

	it("reloads on a local reconnect, dropping the old connection's answer", async () => {
		const s = await started();
		s.store.reload();
		s.local.set({ state: { state: "reconnecting" } });
		expect(s.calls).toHaveLength(1);
		s.local.set({ state: connected(2) });
		s.local.set({ state: connected(2) });
		expect(s.calls).toHaveLength(2);
		s.calls[1]?.ok("new");
		s.calls[0]?.ok("late");
		await tick();
		expect(s.ids()).toEqual(["new"]);
	});

	it("notes the local id when it becomes known", async () => {
		const s = await started({ localId: null });
		s.setLocalId("a");
		s.local.set({ state: connected(1) });
		expect(s.store.getSnapshot().localId).toBe("a");
		expect(s.calls).toHaveLength(0);
	});

	it("loads a host on connect and on a new generation only", async () => {
		const s = await started();
		s.setHosts(host("b", { state: "connecting" }));
		expect(s.calls).toHaveLength(0);
		s.setHosts(host("b"));
		s.setHosts(host("b"));
		expect(s.asked()).toEqual(["b"]);
		s.setHosts(host("b", connected(2)));
		expect(s.asked()).toEqual(["b", "b"]);
		s.calls[1]?.ok("new");
		s.calls[0]?.ok("late");
		await tick();
		expect(s.ids("b")).toEqual(["new"]);
	});

	it("drops a host that is not connected, and its late answer", async () => {
		const s = await started({ hosts: [host("b")] });
		s.store.reload("b");
		s.setHosts(host("b", { state: "reconnecting" }));
		expect(s.store.getSnapshot().hosts).toEqual({});
		s.calls[0]?.ok("late");
		await tick();
		expect(s.store.getSnapshot().hosts).toEqual({});
		s.store.reload("b");
		s.event("b");
		expect(s.calls).toHaveLength(1);
		s.setHosts(host("b"));
		expect(s.calls).toHaveLength(2);
	});

	it("stops listening with the last subscriber and loads again later", async () => {
		const s = await started({ hosts: [host("b")] });
		s.un();
		await tick();
		expect(s.unlisten).toHaveBeenCalled();
		expect(s.hosts.size()).toBe(0);
		expect(s.local.size()).toBe(0);
		s.event("a");
		expect(s.calls).toHaveLength(0);
		s.store.subscribe(() => {});
		expect(s.asked()).toEqual([undefined, "b"]);
	});
});
