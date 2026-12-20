import { describe, expect, it, vi } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import { toClientRoom } from "../roomKeys.ts";
import { createRoomsProjection, type RoomsUpdater } from "../roomsProjection.ts";
import type { DbLoadOutcome } from "../roomsStoreProbe.ts";
import type { RoomChange } from "../roomsWire.ts";
import type { Room, WireRoom } from "../types.ts";
import { createHostRoomsRunner } from "./hostRoomsRunner.ts";
import type { RoomListStorage } from "./roomListCache.ts";

const LOCAL = asDaemonId("local");
const A = asDaemonId("a");
const B = asDaemonId("b");

const wire = (id: string, extra: Record<string, unknown> = {}): WireRoom =>
	({
		id,
		name: `room ${id}`,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...extra,
	}) as unknown as WireRoom;
const outcome = (rooms: WireRoom[], seq = 1): DbLoadOutcome => ({ rooms, skipped: [], seq });
const ids = (rs: readonly Room[]) => rs.map((r) => `${r.daemon}/${r.id}`);

function memory(): RoomListStorage & { map: Map<string, string> } {
	const map = new Map<string, string>();
	return {
		map,
		getItem: (k) => map.get(k) ?? null,
		setItem: (k, v) => void map.set(k, v),
		removeItem: (k) => void map.delete(k),
	};
}

function setup(liveHosts: Set<string> = new Set(["a", "b"])) {
	const projection = createRoomsProjection();
	projection.setHostOrder([A, B]);
	let rooms: Room[] = [toClientRoom(LOCAL, wire("l1"))];
	const storage = memory();
	const loads = new Map<string, { resolve(o: DbLoadOutcome): void; reject(e: unknown): void }>();
	const load = vi.fn(
		(daemon: string) =>
			new Promise<DbLoadOutcome>((resolve, reject) => loads.set(daemon, { resolve, reject })),
	);
	// A manual clock: timers run only when the test says so.
	const timers: { ms: number; fn: () => void; cancelled: boolean }[] = [];
	const loadedChanges = vi.fn();
	const runner = createHostRoomsRunner({
		projection,
		apply: (u: RoomsUpdater) => {
			rooms = u(rooms);
		},
		load,
		storage,
		isLive: (d) => liveHosts.has(d),
		schedule: (fn, ms) => {
			const t = { ms, fn, cancelled: false };
			timers.push(t);
			return () => {
				t.cancelled = true;
			};
		},
		onLoadedChange: loadedChanges,
	});
	const flush = () => new Promise((r) => setTimeout(r, 0));
	/** Fires the pending timers (those not cancelled), oldest first. */
	const fireTimers = () => {
		for (const t of timers.splice(0)) if (!t.cancelled) t.fn();
	};
	return {
		load,
		timers,
		fireTimers,
		loadedChanges,
		projection,
		runner,
		storage,
		loads,
		liveHosts,
		flush,
		get rooms() {
			return rooms;
		},
	};
}

describe("host rooms runner", () => {
	it("loads live rooms and writes the cache only from them", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.runner.onRooms(s.rooms);
		expect(s.storage.map.size).toBe(0); // nothing live yet
		s.loads.get("a")?.resolve(outcome([wire("x", { repoRoot: "/r" }), wire("y")]));
		await s.flush();
		expect(ids(s.rooms)).toEqual(["local/l1", "a/x", "a/y"]);
		s.runner.onRooms(s.rooms);
		expect(JSON.parse(s.storage.map.get("skein:hostRooms:a") ?? "null")).toEqual([
			{ id: "x", name: "room x", repoRoot: "/r" },
			{ id: "y", name: "room y" },
		]);
	});

	it("shows cached stubs, never rewrites the cache from them", async () => {
		const s = setup();
		s.storage.setItem("skein:hostRooms:a", JSON.stringify([{ id: "x", name: "Old" }]));
		s.liveHosts.delete("a");
		s.runner.run([{ daemon: A, kind: "stub" }]);
		expect(s.rooms.map((r) => [r.key, r.name, r.harnesses.length])).toEqual([
			["local/l1", "room l1", 0],
			["a/x", "Old", 0],
		]);
		const stored = s.storage.map.get("skein:hostRooms:a");
		s.liveHosts.add("a"); // even if the list says live, stubs are not a live load
		s.runner.onRooms(s.rooms);
		expect(s.storage.map.get("skein:hostRooms:a")).toBe(stored);
	});

	it("a load that fails falls back to stubs and closes the slot", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const s = setup();
		s.storage.setItem("skein:hostRooms:a", JSON.stringify([{ id: "x", name: "Old" }]));
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.loads.get("a")?.reject(new Error("boom"));
		await s.flush();
		expect(ids(s.rooms)).toEqual(["local/l1", "a/x"]);
		// Slot closed: an event is dropped, not queued.
		const put: RoomChange = { type: "roomPut", room: wire("z") };
		expect(s.projection.apply({ origin: "o", changes: [put], daemon: "a", seq: 5 })).toBeNull();
		warn.mockRestore();
	});

	describe("retry of a failed load", () => {
		const fail = async (s: ReturnType<typeof setup>, daemon: string) => {
			s.loads.get(daemon)?.reject(new Error("boom"));
			await s.flush();
		};

		it("backs off 1 s, 2 s, 5 s, then every 5 s, and loads again", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			const seen: number[] = [];
			for (let i = 0; i < 5; i++) {
				await fail(s, "a");
				seen.push(s.timers.filter((t) => !t.cancelled).at(-1)?.ms ?? -1);
				s.fireTimers();
			}
			expect(seen).toEqual([1000, 2000, 5000, 5000, 5000]);
			expect(s.load).toHaveBeenCalledTimes(6);
			warn.mockRestore();
		});

		it("installs the rooms when a retry succeeds, and stops retrying", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			await fail(s, "a");
			expect(s.runner.isLoaded(A)).toBe(false);
			s.fireTimers();
			s.loads.get("a")?.resolve(outcome([wire("x")]));
			await s.flush();
			expect(ids(s.rooms)).toEqual(["local/l1", "a/x"]);
			expect(s.runner.isLoaded(A)).toBe(true);
			expect(s.timers.filter((t) => !t.cancelled)).toHaveLength(0);
			warn.mockRestore();
		});

		it("is cancelled by a newer action for the daemon", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			await fail(s, "a");
			s.liveHosts.delete("a");
			s.runner.run([{ daemon: A, kind: "stub" }]);
			s.fireTimers();
			expect(s.load).toHaveBeenCalledTimes(1);
			warn.mockRestore();
		});

		it("is not started for a host that is no longer connected", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			s.liveHosts.delete("a");
			await fail(s, "a");
			expect(s.timers).toHaveLength(0);
			warn.mockRestore();
		});

		it("does not fire after disposal", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			await fail(s, "a");
			s.runner.dispose();
			s.fireTimers();
			expect(s.load).toHaveBeenCalledTimes(1);
			warn.mockRestore();
		});

		it("reports loaded only while the rooms are the connection's live ones", async () => {
			const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
			const s = setup();
			s.runner.run([{ daemon: A, kind: "load" }]);
			expect(s.runner.isLoaded(A)).toBe(false);
			s.loads.get("a")?.resolve(outcome([wire("x")]));
			await s.flush();
			expect(s.runner.isLoaded(A)).toBe(true);
			expect(s.loadedChanges).toHaveBeenCalledTimes(1);
			s.liveHosts.delete("a");
			s.runner.run([{ daemon: A, kind: "stub" }]);
			expect(s.runner.isLoaded(A)).toBe(false);
			expect(s.loadedChanges).toHaveBeenCalledTimes(2);
			warn.mockRestore();
		});
	});

	it("a new connection of a loaded host goes back to stubs until its load finishes", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.loads.get("a")?.resolve(outcome([wire("x", { harnesses: [{ id: "h1" }] })]));
		await s.flush();
		s.runner.onRooms(s.rooms);
		expect(s.runner.isLoaded(A)).toBe(true);
		expect(s.rooms.find((r) => r.id === "x")?.harnesses).toHaveLength(1);
		// A second "load" action = a new connection (new instance).
		s.runner.run([{ daemon: A, kind: "load" }]);
		expect(s.runner.isLoaded(A)).toBe(false);
		const stub = s.rooms.find((r) => r.id === "x");
		expect(stub?.harnesses).toEqual([]); // no old harness stays mounted
		s.loads.get("a")?.resolve(outcome([wire("x", { harnesses: [{ id: "h1" }] })], 2));
		await s.flush();
		expect(s.runner.isLoaded(A)).toBe(true);
		expect(s.rooms.find((r) => r.id === "x")?.harnesses).toHaveLength(1);
	});

	it("discards a load that a newer action superseded", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.liveHosts.delete("a");
		s.runner.run([{ daemon: A, kind: "stub" }]);
		s.loads.get("a")?.resolve(outcome([wire("late")]));
		await s.flush();
		expect(ids(s.rooms)).toEqual(["local/l1"]);
	});

	it("drop removes the rooms and keeps the cache, forget removes both", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.loads.get("a")?.resolve(outcome([wire("x")]));
		await s.flush();
		s.runner.onRooms(s.rooms);
		s.runner.run([{ daemon: A, kind: "drop" }]);
		expect(ids(s.rooms)).toEqual(["local/l1"]);
		expect(s.storage.map.has("skein:hostRooms:a")).toBe(true);
		s.runner.run([{ daemon: A, kind: "forget" }]);
		expect(s.storage.map.has("skein:hostRooms:a")).toBe(false);
	});

	it("does not write the cache once the host is no longer connected", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.loads.get("a")?.resolve(outcome([wire("x")]));
		await s.flush();
		s.liveHosts.delete("a");
		s.runner.onRooms(s.rooms);
		expect(s.storage.map.has("skein:hostRooms:a")).toBe(false);
	});

	it("rewrites the cache when a live host's rooms change, not when they do not", async () => {
		const s = setup();
		s.runner.run([{ daemon: A, kind: "load" }]);
		s.loads.get("a")?.resolve(outcome([wire("x")], 1));
		await s.flush();
		s.runner.onRooms(s.rooms);
		const set = vi.spyOn(s.storage, "setItem");
		s.runner.onRooms(s.rooms);
		expect(set).not.toHaveBeenCalled();
		const update = s.projection.apply({
			origin: "o",
			daemon: "a",
			seq: 2,
			changes: [{ type: "roomPut", room: wire("x", { name: "Renamed" }) }],
		});
		expect(update).not.toBeNull();
		const next = update?.(s.rooms) ?? [];
		s.runner.onRooms(next);
		expect(set).toHaveBeenCalledTimes(1);
	});
});
