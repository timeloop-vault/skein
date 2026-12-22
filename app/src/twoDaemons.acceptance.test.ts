// #986 acceptance, part 1 (shown and opened): two daemons hold a room "r1"
// with harnesses "h1" and "h2", the same ids on purpose, and the real modules
// keep them apart. Part 2 (twoDaemons.routing.acceptance.test.ts) covers routing.

import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("./frontendLog.ts", () => ({ logBoth: vi.fn(), logToRust: vi.fn() }));

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { harnessActivity } from "./harnessActivity.ts";
import { switchActiveHarness } from "./harnessLifecycleCommands.ts";
import { stubRooms } from "./hosts/roomListCache.ts";
import { pickBootRoom } from "./lastActiveRoom.ts";
import { decideOpen, type OpenTarget } from "./openRequest.ts";
import { clickTargetKeys, resolveKeyedTarget } from "./osNotifyClick.ts";
import {
	applyUpdate,
	phaseMirror,
	resetPhaseMirror,
	resetPhaseMirrorStart,
} from "./phaseMirror.ts";
import { phaseUpdate, wireActivity } from "./phaseTestSupport.ts";
import { LAST_ACTIVE_ROOM_ITEM, migratePrefKeys } from "./prefsKeyMigration.ts";
import { repairedActiveRoomId } from "./remoteRoomEffects.ts";
import { cycleTarget, RequestedActiveHarness } from "./requestedActiveHarness.ts";
import type { CommandDeps, RoomCommand } from "./roomCommands.ts";
import { buildStrip } from "./roomGroups.ts";
import { createRoomsProjection, type RoomsUpdater } from "./roomsProjection.ts";
import type { RoomChange, RoomsChanged } from "./roomsWire.ts";
import type { Room, WireHarness, WireRoom } from "./types.ts";

const A = asDaemonId("d-a");
const B = asDaemonId("d-b");
const rA = roomKey(A, "r1");
const rB = roomKey(B, "r1");
const hA = (id: string) => harnessKey(A, id);
const hB = (id: string) => harnessKey(B, id);

const wharness = (id: string): WireHarness =>
	({ id, kind: "shell", name: id }) as unknown as WireHarness;
const wroom = (name: string): WireRoom =>
	({
		id: "r1",
		name,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [wharness("h1"), wharness("h2")],
		activeHarnessId: "h1",
		repoRoot: "/repo",
		cwd: "/repo",
	}) as unknown as WireRoom;

const put = (r: WireRoom): RoomChange => ({ type: "roomPut", room: r });
const ev = (daemon: string, seq: number, changes: RoomChange[]): RoomsChanged => ({
	origin: "o",
	changes,
	seq,
	daemon,
});
const run = (up: RoomsUpdater | null, prev: readonly Room[]): Room[] => {
	if (up === null) throw new Error("expected an updater");
	return up(prev);
};

/** Both daemons loaded; A's seq numbering (100) is far above B's (5). B's
 *  event at seq 3 is covered by its load, the one at 6 is not and applies. */
function loadBoth() {
	const p = createRoomsProjection();
	p.begin(A);
	p.begin(B);
	expect(p.apply(ev(B, 3, [put(wroom("covered"))]))).toBeNull();
	expect(p.apply(ev(B, 6, [put(wroom("b-buffered"))]))).toBeNull();
	let state = p.finish(A, [wroom("a-room")], 100)([]);
	state = p.finish(B, [wroom("b-room")], 5)(state);
	return { p, state };
}

beforeEach(() => {
	resetPhaseMirror();
	resetPhaseMirrorStart();
});

describe("two daemons holding the same room and harness ids: shown", () => {
	it("holds two rooms with different keys, each daemon on its own seq numbering", () => {
		const { state } = loadBoth();
		expect(state.map((r) => [r.id, r.key, r.daemon, r.name])).toEqual([
			["r1", rA, A, "a-room"],
			["r1", rB, B, "b-buffered"],
		]);
		expect(state[1]?.harnesses.map((h) => h.key)).toEqual([hB("h1"), hB("h2")]);
	});

	it("a rename from B changes only B's room; A keeps its object identity", () => {
		const { p, state } = loadBoth();
		const next = run(p.apply(ev(B, 7, [put(wroom("b-renamed"))])), state);
		expect(next.map((r) => r.name)).toEqual(["a-room", "b-renamed"]);
		expect(next[0]).toBe(state[0]);
		expect(next[1]).not.toBe(state[1]);
		// A's own event at a seq A's load already covers is dropped.
		expect(p.apply(ev(A, 50, [put(wroom("stale"))]))).toBeNull();
		const renamedA = run(p.apply(ev(A, 101, [put(wroom("a-renamed"))])), next);
		expect(renamedA.map((r) => r.name)).toEqual(["a-renamed", "b-renamed"]);
		expect(renamedA[1]).toBe(next[1]);
	});

	it("removing B's room leaves A's", () => {
		const { p, state } = loadBoth();
		const next = run(p.apply(ev(B, 8, [{ type: "roomRemoved", roomId: "r1" }])), state);
		expect(next).toEqual([state[0]]);
		expect(next[0]).toBe(state[0]);
	});

	it("builds two separate groups for the same repoRoot", () => {
		const { p, state } = loadBoth();
		// A worktree room on each daemon makes the repo a group (a lone room is no group).
		const wt = { ...wroom("wt"), id: "r2", cwd: "/repo-wt/r2" } as WireRoom;
		let next = run(p.apply(ev(A, 101, [put(wt)])), state);
		next = run(p.apply(ev(B, 9, [put(wt)])), next);
		const strip = buildStrip(next);
		expect(strip).toHaveLength(2);
		const groups = strip.map((s) => (s.kind === "group" ? s : null));
		expect(groups[0]?.lead?.key).toBe(rA);
		expect(groups[1]?.lead?.key).toBe(rB);
		expect(groups[0]?.members.map((r) => r.key)).toEqual([roomKey(A, "r2")]);
		expect(groups[1]?.members.map((r) => r.key)).toEqual([roomKey(B, "r2")]);
		expect(groups[0]?.key).not.toBe(groups[1]?.key);
		expect(groups[1]?.key).toContain(B);
	});

	it("holds a phase per key for the same harness id, permission only where it is", () => {
		applyUpdate(phaseUpdate("h1", { daemon: A, seq: 900, view: wireActivity("running") }));
		applyUpdate(phaseUpdate("h1", { daemon: B, seq: 2, view: wireActivity("permission") }));
		expect(harnessActivity.get(hA("h1"))?.phase).toBe("running");
		expect(harnessActivity.get(hB("h1"))?.phase).toBe("permission");
		expect([...phaseMirror.permissionIds()]).toEqual([hB("h1")]);
		applyUpdate(phaseUpdate("h1", { daemon: B, seq: 3, view: wireActivity("waiting") }));
		expect([...phaseMirror.permissionIds()]).toEqual([]);
		expect(harnessActivity.get(hA("h1"))?.phase).toBe("running");
	});
});

describe("two daemons holding the same room and harness ids: opened", () => {
	const jump = (daemon: string | null): OpenTarget => ({
		kind: "jump",
		roomId: "r1",
		harnessId: "h1",
		daemon,
	});

	it("a jump naming B resolves to B's keys, one naming nobody to the local daemon's", () => {
		const { state } = loadBoth();
		expect(decideOpen(jump(B), state, null, A)).toEqual({
			kind: "jump",
			room: rB,
			harness: hB("h1"),
			notice: null,
		});
		expect(decideOpen(jump(null), state, null, A)).toEqual({
			kind: "jump",
			room: rA,
			harness: hA("h1"),
			notice: null,
		});
	});

	it("a jump naming B reads roomGone once B's room is removed, though A still has r1", () => {
		const { p, state } = loadBoth();
		const next = run(p.apply(ev(B, 8, [{ type: "roomRemoved", roomId: "r1" }])), state);
		expect(decideOpen(jump(B), next, null, A)).toMatchObject({ notice: "roomGone" });
		expect(decideOpen(jump(A), next, null, A)).toMatchObject({ room: rA, notice: null });
	});

	it("a notification click naming B resolves to B's room and harness", () => {
		const { p, state } = loadBoth();
		const keys = clickTargetKeys({ daemon: B, roomId: "r1", harnessId: "h2" }, A);
		expect(keys).toEqual({ room: rB, harness: hB("h2") });
		expect(resolveKeyedTarget(state, keys ?? { room: rA, harness: null })).toEqual({
			found: true,
			hasHarness: true,
		});
		const next = run(p.apply(ev(B, 8, [{ type: "roomRemoved", roomId: "r1" }])), state);
		expect(resolveKeyedTarget(next, keys ?? { room: rA, harness: null })).toEqual({
			found: false,
		});
	});

	it("switching B's active harness does not touch A's room", async () => {
		const { state } = loadBoth();
		const sent: { daemon: string; commands: RoomCommand[] }[] = [];
		const deps: CommandDeps = {
			execute: async (daemon, commands) => {
				sent.push({ daemon, commands });
				return { refused: [], revisions: [] };
			},
		};
		const memory = new RequestedActiveHarness();
		const opts = { memory, now: () => 0 };
		await switchActiveHarness(state, rB, hB("h2"), deps, opts);
		expect(sent).toEqual([
			{ daemon: B, commands: [{ type: "setActiveHarness", roomId: "r1", harnessId: "h2" }] },
		]);
		const [roomA, roomB] = state as [Room, Room];
		expect(memory.effectiveActive(roomB, 1)).toBe(hB("h2"));
		expect(memory.effectiveActive(roomA, 1)).toBe(hA("h1"));
		// A's h1 is already active on A: no command, though B's memory holds the same bare ids.
		await switchActiveHarness(state, rA, hA("h1"), deps, opts);
		expect(sent).toHaveLength(1);
		// Cycling A's room is unaffected by B's pending request.
		expect(cycleTarget(memory, roomA, 1, 1)).toBe(hA("h2"));
		expect(cycleTarget(memory, roomB, 1, 1)).toBe(hB("h1"));
	});
});

describe("two daemons holding the same room id: saved prefs", () => {
	it("a saved bare lastActiveRoom picks the local daemon's room at boot, never B's", () => {
		const items = new Map<string, string>([[LAST_ACTIVE_ROOM_ITEM, "r1"]]);
		const storage = {
			getItem: (k: string) => items.get(k) ?? null,
			setItem: (k: string, v: string) => void items.set(k, v),
			removeItem: (k: string) => void items.delete(k),
			key: (i: number) => [...items.keys()][i] ?? null,
			clear: () => items.clear(),
			get length() {
				return items.size;
			},
		} as Storage;
		migratePrefKeys(storage, A);
		const saved = storage.getItem(LAST_ACTIVE_ROOM_ITEM);
		expect(saved).toBe(rA);
		// B's room comes first in the list, so a bare-id match would have picked it.
		const { state } = loadBoth();
		const rooms = [state[1], state[0]] as Room[];
		expect(pickBootRoom(rooms, saved as typeof rA, new Set())).toBe(rA);
	});
});

describe("selection is empty, then rooms arrive from another daemon (#1026)", () => {
	const pick = (rooms: readonly Room[], remembered: typeof rB | null = null) =>
		repairedActiveRoomId(rooms, "", new Map(), remembered);

	it("picks B's room after A finished with no rooms", () => {
		const p = createRoomsProjection();
		p.begin(A);
		p.begin(B);
		let state = p.finish(A, [], 1)([]);
		expect(pick(state)).toBeNull();
		state = p.finish(B, [wroom("b-room")], 1)(state);
		expect(pick(state)).toBe(rB);
	});

	it("picks B's room when all of A's are archived", () => {
		const p = createRoomsProjection();
		p.begin(A);
		p.begin(B);
		let state = p.finish(A, [{ ...wroom("a-room"), archived: 1 } as WireRoom], 1)([]);
		expect(pick(state, rA)).toBeNull();
		state = p.finish(B, [wroom("b-room")], 1)(state);
		expect(pick(state, rA)).toBe(rB);
	});

	it("keeps the pick made on B's stubs when the live rooms replace them", () => {
		const p = createRoomsProjection();
		p.begin(A);
		let state = p.finish(A, [], 1)([]);
		state = p.replace(B, stubRooms(B, [{ id: "r1", name: "b-room" }]))(state);
		const picked = pick(state, rB);
		expect(picked).toBe(rB);
		p.begin(B);
		state = p.finish(B, [wroom("b-room")], 1)(state);
		expect(state.map((r) => r.key)).toEqual([picked]);
		expect(repairedActiveRoomId(state, rB, new Map(), rB)).toBeNull();
	});
});
