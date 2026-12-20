// #988 / D13: the strip across hosts. Local first, then each host in host-list
// order, each daemon keeping its own order; a repo group never spans two
// daemons; drag only within one daemon.

import { describe, expect, it } from "vitest";
import { asDaemonId, type DaemonId } from "./daemonKeys.ts";
import { resolveRowDrop, resolveTopDrop } from "./roomDrop.ts";
import { buildStrip, segmentId } from "./roomGroups.ts";
import { toClientRoom } from "./roomKeys.ts";
import { createRoomsProjection } from "./roomsProjection.ts";
import type { Room, WireRoom } from "./types.ts";

const LOCAL = asDaemonId("local");
const A = asDaemonId("a");
const B = asDaemonId("b");

const room = (daemon: DaemonId, id: string, repoRoot?: string, cwd?: string): Room =>
	toClientRoom(daemon, {
		id,
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...(repoRoot ? { repoRoot } : {}),
		...(cwd ? { cwd } : {}),
	} as unknown as WireRoom);

const ids = (rs: readonly Room[]) => rs.map((r) => r.key);
const segIds = (rs: readonly Room[]) => buildStrip(rs).map(segmentId);

// Interleaved input, as events from three daemons would leave it.
const interleaved = (): Room[] => [
	room(B, "b1"),
	room(LOCAL, "l1"),
	room(A, "a1"),
	room(B, "b2"),
	room(LOCAL, "l2"),
	room(A, "a2"),
];

describe("strip order across hosts", () => {
	it("is local, then A, then B, each daemon's own order kept", () => {
		const ordered = createRoomsProjection().setHostOrder([A, B])(interleaved());
		expect(ids(ordered)).toEqual(["local/l1", "local/l2", "a/a1", "a/a2", "b/b1", "b/b2"]);
		expect(segIds(ordered)).toEqual([
			"r:local/l1",
			"r:local/l2",
			"r:a/a1",
			"r:a/a2",
			"r:b/b1",
			"r:b/b2",
		]);
	});

	it("follows the host list when it is reversed", () => {
		const ordered = createRoomsProjection().setHostOrder([B, A])(interleaved());
		expect(ids(ordered)).toEqual(["local/l1", "local/l2", "b/b1", "b/b2", "a/a1", "a/a2"]);
	});
});

describe("repo groups across hosts", () => {
	const rooms = [
		room(LOCAL, "lm", "/repo", "/repo"),
		room(LOCAL, "lw", "/repo", "/repo-wt/x"),
		room(A, "am", "/repo", "/repo"),
		room(A, "aw", "/repo", "/repo-wt/x"),
	];

	it("never spans two daemons even with the same repoRoot", () => {
		const strip = buildStrip(rooms);
		expect(strip).toHaveLength(2);
		for (const seg of strip) {
			expect(seg.kind).toBe("group");
			if (seg.kind !== "group") continue;
			const daemons = new Set([seg.lead, ...seg.members].map((r) => r?.daemon));
			expect(daemons.size).toBe(1);
		}
		expect(strip.map((s) => (s.kind === "group" ? s.key : ""))).toEqual(["local//repo", "a//repo"]);
	});

	it("a lone same-path room on another host does not join a group", () => {
		const strip = buildStrip([...rooms.slice(0, 2), room(A, "am", "/repo", "/repo")]);
		expect(strip.map((s) => s.kind)).toEqual(["group", "plain"]);
	});
});

describe("drag across hosts", () => {
	const ordered = createRoomsProjection().setHostOrder([A, B])(interleaved());

	it("refuses a top-row drop onto another host's segment", () => {
		for (const [from, to] of [
			["r:local/l1", "r:a/a1"],
			["r:a/a2", "r:b/b1"],
			["r:b/b1", "r:local/l2"],
		] as const) {
			for (const place of ["before", "after"] as const) {
				expect(resolveTopDrop(ordered, from, to, place)).toBe(ordered);
			}
		}
	});

	it("still reorders within one host", () => {
		const moved = resolveTopDrop(ordered, "r:a/a2", "r:a/a1", "before");
		expect(ids(moved)).toEqual(["local/l1", "local/l2", "a/a2", "a/a1", "b/b1", "b/b2"]);
	});

	it("refuses a second-row drop onto a member of another host's group", () => {
		const rooms = [
			room(LOCAL, "lm", "/repo", "/repo"),
			room(LOCAL, "lw", "/repo", "/repo-wt/x"),
			room(A, "am", "/repo", "/repo"),
			room(A, "aw", "/repo", "/repo-wt/x"),
		];
		expect(resolveRowDrop(rooms, rooms[1]?.key as never, rooms[3]?.key as never, "before")).toBe(
			rooms,
		);
	});
});
