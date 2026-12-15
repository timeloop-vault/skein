import { describe, expect, it, vi } from "vitest";
import type { RoomCommand, RoomsExecuteOutcome } from "./roomCommands.ts";
import type { Room } from "./types.ts";
import { pendingSetInFlight, writeAttentionClear, writePending } from "./viewFieldWrites.ts";

const rooms = (pending: number, attention = false): Room[] =>
	[
		{
			id: "r1",
			revision: 4,
			...(attention ? { attention: true } : {}),
			harnesses: [{ id: "h1", pendingNotifications: pending }],
		},
	] as unknown as Room[];

const ok: RoomsExecuteOutcome = { refused: [] } as unknown as RoomsExecuteOutcome;
const refused = (reason: string): RoomsExecuteOutcome =>
	({ refused: [{ reason }] }) as unknown as RoomsExecuteOutcome;

function deps(outcome: RoomsExecuteOutcome) {
	const sent: RoomCommand[][] = [];
	return {
		sent,
		deps: {
			execute: vi.fn(async (c: RoomCommand[]) => {
				sent.push(c);
				return outcome;
			}),
		},
	};
}

describe("writePending", () => {
	it("sends patchHarness with the room revision and does not touch local state", async () => {
		const ref = { current: rooms(0) };
		const { sent, deps: d } = deps(ok);
		await writePending(ref, "h1", 1, undefined, d);
		expect(sent).toEqual([
			[
				{
					type: "patchHarness",
					roomId: "r1",
					harnessId: "h1",
					expectedRevision: 4,
					fields: { pendingNotifications: 1 },
				},
			],
		]);
		expect(ref.current[0]?.harnesses[0]?.pendingNotifications).toBe(0);
	});

	it("sends nothing once the state matches the target", async () => {
		const { sent, deps: d } = deps(ok);
		await writePending({ current: rooms(1) }, "h1", 1, undefined, d);
		await writePending({ current: rooms(0) }, "h1", 0, "r1", d);
		expect(sent).toEqual([]);
	});

	it("treats unknown_harness as a quiet no-op", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const { deps: d } = deps(refused("unknown_harness"));
		await writePending({ current: rooms(1) }, "h1", 0, "r1", d);
		expect(warn).not.toHaveBeenCalled();
		warn.mockRestore();
	});

	it("logs any other refusal", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const { deps: d } = deps(refused("invalid_field"));
		await writePending({ current: rooms(1) }, "h1", 0, "r1", d);
		expect(warn).toHaveBeenCalledOnce();
		warn.mockRestore();
	});
});

describe("writePending in flight", () => {
	function gated() {
		const sent: RoomCommand[][] = [];
		const releases: Array<() => void> = [];
		return {
			sent,
			releases,
			deps: {
				execute: vi.fn(
					(c: RoomCommand[]) =>
						new Promise<RoomsExecuteOutcome>((resolve) => {
							sent.push(c);
							releases.push(() => resolve(ok));
						}),
				),
			},
		};
	}

	it("a burst of sets sends one patch and reports the set in flight", async () => {
		const ref = { current: rooms(0) };
		const g = gated();
		const first = writePending(ref, "h1", 1, undefined, g.deps);
		expect(pendingSetInFlight(ref, "h1")).toBe(true);
		const second = writePending(ref, "h1", 1, undefined, g.deps);
		const third = writePending(ref, "h1", 1, undefined, g.deps);
		expect(g.sent).toHaveLength(1);
		g.releases[0]?.();
		await Promise.all([first, second, third]);
		// Settled, but the state does not show the badge yet: still live.
		expect(pendingSetInFlight(ref, "h1")).toBe(true);
		ref.current = rooms(1);
		expect(pendingSetInFlight(ref, "h1")).toBe(false);
	});

	it("a clear during an in-flight set is sent after it, though the state reads 0", async () => {
		const ref = { current: rooms(0) };
		const g = gated();
		const set = writePending(ref, "h1", 1, undefined, g.deps);
		const clear = writePending(ref, "h1", 0, "r1", g.deps);
		expect(g.sent).toHaveLength(1);
		g.releases[0]?.();
		await set;
		await Promise.resolve();
		await Promise.resolve();
		expect(g.sent).toHaveLength(2);
		expect(g.sent[1]).toEqual([
			{
				type: "patchHarness",
				roomId: "r1",
				harnessId: "h1",
				expectedRevision: 4,
				fields: { pendingNotifications: 0 },
			},
		]);
		g.releases[1]?.();
		await clear;
	});

	const roomsFor = (id: string, pending: number): Room[] =>
		[
			{ id: "r9", revision: 2, harnesses: [{ id, pendingNotifications: pending }] },
		] as unknown as Room[];

	it("a clear after the set's reply but before the event is still sent", async () => {
		const ref = { current: roomsFor("hA", 0) };
		const g = gated();
		const set = writePending(ref, "hA", 1, undefined, g.deps);
		g.releases[0]?.();
		await set;
		const clear = writePending(ref, "hA", 0, "r9", g.deps);
		await Promise.resolve();
		await Promise.resolve();
		expect(g.sent).toHaveLength(2);
		expect(g.sent[1]).toEqual([
			{
				type: "patchHarness",
				roomId: "r9",
				harnessId: "hA",
				expectedRevision: 2,
				fields: { pendingNotifications: 0 },
			},
		]);
		g.releases[1]?.();
		await clear;
		expect(pendingSetInFlight(ref, "hA")).toBe(false);
	});

	it("an entry ends when the state shows the badge", async () => {
		const ref = { current: roomsFor("hB", 0) };
		const g = gated();
		void writePending(ref, "hB", 1, undefined, g.deps);
		expect(pendingSetInFlight(ref, "hB")).toBe(true);
		ref.current = roomsFor("hB", 1);
		expect(pendingSetInFlight(ref, "hB")).toBe(false);
		g.releases[0]?.();
	});

	it("a failed set ends the entry at once", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const ref = { current: roomsFor("hD", 0) };
		const { deps: d } = deps(refused("invalid_field"));
		await writePending(ref, "hD", 1, undefined, d);
		expect(pendingSetInFlight(ref, "hD")).toBe(false);
		warn.mockRestore();
	});

	it("a set that never settles stops blocking after 3 s and a clear goes out", async () => {
		vi.useFakeTimers();
		try {
			const ref = { current: roomsFor("hC", 0) };
			const sent: RoomCommand[][] = [];
			let now = 1000;
			const d = {
				now: () => now,
				execute: vi.fn((c: RoomCommand[]) => {
					sent.push(c);
					return c.length > 0 && sent.length === 1
						? new Promise<RoomsExecuteOutcome>(() => {})
						: Promise.resolve(ok);
				}),
			};
			void writePending(ref, "hC", 1, undefined, d);
			// A second set is skipped while live.
			void writePending(ref, "hC", 1, undefined, d);
			expect(sent).toHaveLength(1);
			// A clear waits, but only for the entry's remaining life.
			now = 2000;
			const clear = writePending(ref, "hC", 0, "r9", d);
			await vi.advanceTimersByTimeAsync(1999);
			expect(sent).toHaveLength(1);
			await vi.advanceTimersByTimeAsync(2);
			await clear;
			expect(sent).toHaveLength(2);
			now = 4100;
			expect(pendingSetInFlight(ref, "hC", now)).toBe(false);
			// A later set is sent again.
			await writePending(ref, "hC", 1, undefined, d);
			expect(sent).toHaveLength(3);
		} finally {
			vi.useRealTimers();
		}
	});
});

describe("writeAttentionClear", () => {
	it("sends patchRoom with attention null", async () => {
		const { sent, deps: d } = deps(ok);
		await writeAttentionClear({ current: rooms(0, true) }, "r1", d);
		expect(sent).toEqual([
			[{ type: "patchRoom", roomId: "r1", expectedRevision: 4, fields: { attention: null } }],
		]);
	});

	it("sends nothing when unmarked", async () => {
		const { sent, deps: d } = deps(ok);
		await writeAttentionClear({ current: rooms(0) }, "r1", d);
		expect(sent).toEqual([]);
	});
});
