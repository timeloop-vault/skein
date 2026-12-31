import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey, type RoomKey, roomKey } from "../daemonKeys.ts";
import { buildStrip } from "../roomGroups.ts";
import { roomKeys, TEST_DAEMON } from "../testDaemon.ts";
import type { Room } from "../types.ts";
import {
	buildControlCenter,
	type HarnessSnapshot,
	isTurnStart,
	parseStatusLine,
	type RoomSnapshot,
	roomAttention,
	roomLastActivity,
	type SignoffSnapshot,
} from "./model.ts";

function room(id: string, opts: Partial<Room> = {}): Room {
	return {
		id,
		...roomKeys(id),
		name: id,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: [],
		activeHarnessId: "",
		...opts,
	};
}

const rk = (id: string) => roomKey(TEST_DAEMON, id);
const hk = (id: string) => harnessKey(TEST_DAEMON, id);

function h(
	status: HarnessSnapshot["status"],
	opts: Partial<HarnessSnapshot> = {},
): HarnessSnapshot {
	return {
		key: hk(`h-${status}`),
		name: "claude",
		kind: "claude",
		status,
		display: status === "spawning" ? "running" : status,
		label: status,
		lastActivityAt: null,
		since: null,
		turnStartedAt: null,
		...opts,
	};
}

function snap(roomId: string, opts: Partial<RoomSnapshot> = {}): RoomSnapshot {
	return {
		roomKey: roomKey(TEST_DAEMON, roomId),
		harnesses: [],
		signoff: null,
		lastStatus: null,
		branch: null,
		...opts,
	};
}

const toMap = (...ss: RoomSnapshot[]) => new Map(ss.map((s) => [s.roomKey, s]));

function signoff(opts: Partial<SignoffSnapshot> = {}): SignoffSnapshot {
	return { approved: false, stale: false, unresolvedCount: 0, unaddressedCount: 0, ...opts };
}

function status(body: string, createdMs = 1000) {
	return { body, createdMs };
}

describe("parseStatusLine", () => {
	it("parses the em dash form", () => {
		expect(parseStatusLine("status: Review — ready to look")).toEqual({
			state: "review",
			task: "ready to look",
			line: "status: Review — ready to look",
		});
	});

	it("accepts a status line with no task part", () => {
		expect(parseStatusLine("status: review")).toEqual({
			state: "review",
			task: "",
			line: "status: review",
		});
	});

	it("accepts ' - ' and '--'", () => {
		expect(parseStatusLine("status: blocked - need key")?.task).toBe("need key");
		expect(parseStatusLine("status: blocked -- need key")?.state).toBe("blocked");
	});

	it("uses only the first line and trims it", () => {
		const p = parseStatusLine("  status: working — a\nmore text — here  ");
		expect(p?.line).toBe("status: working — a");
		expect(p?.task).toBe("a");
	});

	it("returns null for non status lines", () => {
		expect(parseStatusLine("hello")).toBeNull();
		expect(parseStatusLine("")).toBeNull();
		expect(parseStatusLine("done\nstatus: blocked — x")).toBeNull();
	});
});

describe("roomAttention", () => {
	it("permission is blocked", () => {
		const a = roomAttention(snap("r", { harnesses: [h("permission", { since: 5 })] }));
		expect(a).toEqual({
			rank: "blocked",
			reason: "permission",
			since: 5,
			harnessKey: hk("h-permission"),
			seen: false,
		});
	});

	it("permission beats approved-stale review and waiting", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("waiting"), h("permission")],
				signoff: signoff({ approved: true, stale: true }),
			}),
		);
		expect(a.rank).toBe("blocked");
	});

	it("blocked status line blocks an idle room", () => {
		const a = roomAttention(
			snap("r", { harnesses: [h("idle")], lastStatus: status("status: blocked — need you", 42) }),
		);
		expect(a).toMatchObject({ rank: "blocked", reason: "blocked on you", since: 42 });
	});

	it("blocked status is ignored while a harness runs", () => {
		const a = roomAttention(
			snap("r", { harnesses: [h("running")], lastStatus: status("status: blocked — x") }),
		);
		expect(a.rank).toBe("working");
		const b = roomAttention(
			snap("r", { harnesses: [h("spawning")], lastStatus: status("status: blocked — x") }),
		);
		expect(b.rank).toBe("working");
	});

	it("stale approved sign-off is review and beats waiting", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("waiting")],
				signoff: signoff({ approved: true, stale: true }),
				lastStatus: status("status: done — x", 7),
			}),
		);
		expect(a).toMatchObject({ rank: "review", reason: "sign-off stale", since: 7 });
	});

	it("stale approved sign-off does not rank while a harness is running", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("running")],
				signoff: signoff({ approved: true, stale: true }),
			}),
		);
		expect(a.rank).toBe("working");
	});

	it("a review line is superseded by a later turn start", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("idle", { turnStartedAt: 20 })],
				lastStatus: status("status: review — x", 10),
			}),
		);
		expect(a.rank).toBe("idle");
		const b = roomAttention(
			snap("r", {
				harnesses: [h("waiting", { turnStartedAt: 20 })],
				lastStatus: status("status: blocked — x", 10),
			}),
		);
		expect(b.rank).toBe("waiting");
	});

	it("a review line survives its own turn ending (no new turn start)", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("waiting", { turnStartedAt: 5 })],
				lastStatus: status("status: review — x", 10),
			}),
		);
		expect(a.rank).toBe("review");
	});

	it("isTurnStart: permission -> running is not a new turn", () => {
		expect(isTurnStart("permission", "running")).toBe(false);
		expect(isTurnStart("waiting", "running")).toBe(true);
		expect(isTurnStart("idle", "running")).toBe(true);
		expect(isTurnStart("running", "waiting")).toBe(false);
	});

	it("review status line, with open thread count", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("idle")],
				signoff: signoff({ unresolvedCount: 3 }),
				lastStatus: status("status: review — pr", 9),
			}),
		);
		expect(a).toMatchObject({
			rank: "review",
			reason: "ready for review, 3 open threads",
			since: 9,
		});
		const b = roomAttention(snap("r", { lastStatus: status("status: review — pr", 9) }));
		expect(b.reason).toBe("ready for review");
	});

	it("review status is ignored while running", () => {
		const a = roomAttention(
			snap("r", { harnesses: [h("running")], lastStatus: status("status: review — x") }),
		);
		expect(a.rank).toBe("working");
	});

	it("review status is ignored when approved and current", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [h("idle")],
				signoff: signoff({ approved: true }),
				lastStatus: status("status: review — x"),
			}),
		);
		expect(a.rank).toBe("idle");
	});

	it("waiting uses the oldest waiting harness's since", () => {
		const a = roomAttention(
			snap("r", {
				harnesses: [
					h("waiting", { key: hk("a"), since: 20 }),
					h("waiting", { key: hk("b"), since: 10 }),
				],
			}),
		);
		expect(a).toEqual({
			rank: "waiting",
			reason: "your turn",
			since: 10,
			harnessKey: hk("b"),
			seen: false,
		});
	});

	it("waiting beats working", () => {
		expect(roomAttention(snap("r", { harnesses: [h("running"), h("waiting")] })).rank).toBe(
			"waiting",
		);
	});

	it("working and idle report room last activity", () => {
		const w = roomAttention(snap("r", { harnesses: [h("running", { lastActivityAt: 50 })] }));
		expect(w).toMatchObject({ rank: "working", since: 50 });
		const i = roomAttention(
			snap("r", { harnesses: [h("exited"), h("idle", { lastActivityAt: 3 })] }),
		);
		expect(i).toMatchObject({ rank: "idle", since: 3 });
	});

	it("harnessKey names the harness driving the rank", () => {
		const shell = h("idle", { key: hk("shell") });
		expect(
			roomAttention(snap("r", { harnesses: [shell, h("waiting", { key: hk("cc2") })] })).harnessKey,
		).toBe(hk("cc2"));
		expect(
			roomAttention(snap("r", { harnesses: [shell, h("permission", { key: hk("p") })] }))
				.harnessKey,
		).toBe(hk("p"));
		expect(
			roomAttention(snap("r", { harnesses: [shell, h("running", { key: hk("run") })] })).harnessKey,
		).toBe(hk("run"));
		expect(
			roomAttention(snap("r", { harnesses: [shell, h("exited", { key: hk("x") })] })).harnessKey,
		).toBe(hk("shell"));
		const rev = roomAttention(
			snap("r", { harnesses: [shell], lastStatus: status("status: review — x") }),
		);
		expect(rev).toMatchObject({ rank: "review", harnessKey: hk("shell") });
	});

	it("no harnesses is idle", () => {
		expect(roomAttention(snap("r"))).toEqual({
			rank: "idle",
			reason: "idle",
			since: null,
			harnessKey: null,
			seen: false,
		});
	});
});

describe("roomAttention and whether sign-off is required", () => {
	const records = {
		none: {},
		approved: { approved: true },
		stale: { approved: true, stale: true },
	};
	const rank = (over: Partial<SignoffSnapshot>, body?: string) =>
		roomAttention(
			snap("r", {
				harnesses: [h("idle")],
				signoff: signoff(over),
				lastStatus: body ? status(body) : null,
			}),
		);

	it.each(Object.entries(records))("ignores a %s record when not required", (_name, record) => {
		for (const unresolvedCount of [0, 3]) {
			const over = { ...record, unresolvedCount, required: false };
			expect(rank(over).rank).toBe("idle");
			expect(rank(over, "status: review — look").reason).toBe(
				unresolvedCount > 0 ? "ready for review, 3 open threads" : "ready for review",
			);
		}
	});

	it.each([
		["missing", {}],
		["true", { required: true }],
	] as const)("keeps the sign-off ranks when required is %s", (_name, flag) => {
		for (const unresolvedCount of [0, 3]) {
			const extra = { ...flag, unresolvedCount };
			expect(rank({ ...records.stale, ...extra }).reason).toBe("sign-off stale");
			expect(rank({ ...records.approved, ...extra }, "status: review — look").rank).toBe("idle");
			expect(rank({ ...records.none, ...extra }, "status: review — look").rank).toBe("review");
		}
	});
});

describe("roomLastActivity", () => {
	it("takes the max across harnesses and status", () => {
		const s = snap("r", {
			harnesses: [h("idle", { lastActivityAt: 5, since: 9 }), h("idle", { lastActivityAt: 7 })],
			lastStatus: status("x", 8),
		});
		expect(roomLastActivity(s)).toBe(8);
	});

	it("is null without data", () => {
		expect(roomLastActivity(snap("r"))).toBeNull();
	});
});

describe("buildControlCenter", () => {
	const waitingSnap = (id: string, since: number) =>
		snap(id, { harnesses: [h("waiting", { since })] });
	const workingSnap = (id: string, at: number) =>
		snap(id, { harnesses: [h("running", { lastActivityAt: at })] });

	it("sorts rows by rank across plain sections", () => {
		const segs = buildStrip([room("idle"), room("work"), room("wait"), room("perm")]);
		const out = buildControlCenter(
			segs,
			toMap(
				workingSnap("work", 5),
				waitingSnap("wait", 5),
				snap("perm", { harnesses: [h("permission", { since: 1 })] }),
			),
		);
		expect(out.map((s) => s.key)).toEqual(["perm", "wait", "work", "idle"].map(rk));
		expect(out.map((s) => s.rank)).toEqual(["blocked", "waiting", "working", "idle"]);
		expect(out.every((s) => !s.isGroup)).toBe(true);
	});

	it("waiting: oldest since first; working: most recent first", () => {
		const segs = buildStrip([room("a"), room("b"), room("c"), room("d")]);
		const out = buildControlCenter(
			segs,
			toMap(
				waitingSnap("a", 200),
				waitingSnap("b", 100),
				workingSnap("c", 10),
				workingSnap("d", 20),
			),
		);
		expect(out.map((s) => s.key)).toEqual(["b", "a", "d", "c"].map(rk));
	});

	it("falls back to strip order on ties", () => {
		const segs = buildStrip([room("a"), room("b"), room("c")]);
		const out = buildControlCenter(segs, toMap());
		expect(out.map((s) => s.key)).toEqual(["a", "b", "c"].map(rk));
	});

	it("keeps groups from buildStrip and ranks rows inside them", () => {
		const repo = "C:/Repo/Proj";
		const rooms = [
			room("main", { name: "Main", repoRoot: repo, cwd: repo }),
			room("wt1", { repoRoot: repo, cwd: "C:/Repo/Proj-wt/one" }),
			room("wt2", { repoRoot: repo, cwd: "C:/Repo/Proj-wt/two" }),
			room("solo"),
		];
		const segs = buildStrip(rooms);
		const out = buildControlCenter(
			segs,
			toMap(workingSnap("main", 1), waitingSnap("wt2", 5), workingSnap("solo", 99)),
		);
		expect(out.map((s) => s.key)).toHaveLength(2);
		const group = out[0];
		expect(group?.isGroup).toBe(true);
		expect(group?.label).toBe("Main");
		expect(group?.rank).toBe("waiting");
		expect(group?.rows.map((r) => r.room.id)).toEqual(["wt2", "main", "wt1"]);
		expect(out[1]?.key).toBe(rk("solo"));
	});

	it("uses the repo label when the group's lead is not open", () => {
		const repo = "C:/Repo/Proj";
		const rooms = [
			room("wt1", { repoRoot: repo, cwd: "C:/Repo/Proj-wt/one" }),
			room("wt2", { repoRoot: repo, cwd: "C:/Repo/Proj-wt/two" }),
		];
		const segs = buildStrip(rooms);
		const out = buildControlCenter(segs, toMap());
		expect(out).toHaveLength(1);
		expect(out[0]?.isGroup).toBe(true);
		expect(out[0]?.rows.map((r) => r.room.id)).toEqual(["wt1", "wt2"]);
	});

	it("lists rooms missing snapshots as idle", () => {
		const out = buildControlCenter(buildStrip([room("x")]), new Map());
		expect(out[0]?.rows[0]?.attention).toEqual({
			rank: "idle",
			reason: "idle",
			since: null,
			harnessKey: null,
			seen: false,
		});
		expect(out[0]?.rows[0]?.snap.roomKey).toBe(roomKey(TEST_DAEMON, "x"));
	});
});

describe("seen vs unseen waiting", () => {
	const seenW = (id: string, since: number) =>
		h("waiting", { key: hk(id), since, display: "idle" as const });

	it("an unseen waiting harness drives the rank and is not seen", () => {
		const a = roomAttention(
			snap("r", { harnesses: [seenW("a", 1), h("waiting", { key: hk("b"), since: 9 })] }),
		);
		expect(a).toMatchObject({ rank: "waiting", harnessKey: hk("b"), since: 9, seen: false });
	});

	it("all-seen waiting keeps the rank but is flagged seen", () => {
		const a = roomAttention(snap("r", { harnesses: [seenW("a", 4)] }));
		expect(a).toMatchObject({ rank: "waiting", reason: "your turn", since: 4, seen: true });
	});

	it("permission is never seen", () => {
		const a = roomAttention(snap("r", { harnesses: [h("permission", { display: "permission" })] }));
		expect(a.seen).toBe(false);
	});

	it("within the waiting rank unseen sorts before seen, despite a later since", () => {
		const segs = buildStrip([room("seen"), room("unseen")]);
		const out = buildControlCenter(
			segs,
			toMap(
				snap("seen", { harnesses: [seenW("s", 1)] }),
				snap("unseen", { harnesses: [h("waiting", { key: hk("u"), since: 99 })] }),
			),
		);
		expect(out.map((x) => x.key)).toEqual([
			roomKey(TEST_DAEMON, "unseen"),
			roomKey(TEST_DAEMON, "seen"),
		]);
	});
});

describe("two daemons holding the same ids", () => {
	const dB = asDaemonId("d-b");
	const rows = () => {
		const a = room("r");
		const b = room("r", { ...roomKeys("r", dB) });
		const snaps = new Map<RoomKey, RoomSnapshot>([
			[a.key, { ...snap("r"), harnesses: [h("idle", { key: hk("h") })] }],
			[
				b.key,
				{
					...snap("r"),
					roomKey: b.key,
					harnesses: [h("permission", { key: harnessKey(dB, "h") })],
				},
			],
		]);
		return { a, b, out: buildControlCenter(buildStrip([a, b]), snaps) };
	};

	it("the same room id and harness id are two rows with different keys", () => {
		const { a, b, out } = rows();
		const all = out.flatMap((sec) => sec.rows);
		expect(all).toHaveLength(2);
		expect(new Set(all.map((r) => r.room.key))).toEqual(new Set([a.key, b.key]));
		const rowB = all.find((r) => r.room.key === b.key);
		expect(rowB?.attention.rank).toBe("blocked");
		expect(rowB?.attention.harnessKey).toBe(harnessKey(dB, "h"));
		const rowA = all.find((r) => r.room.key === a.key);
		expect(rowA?.attention.rank).toBe("idle");
		expect(rowA?.attention.harnessKey).toBe(hk("h"));
	});

	it("the active room is matched by key", () => {
		const { a, b } = rows();
		const active = b.key;
		expect(a.key === active).toBe(false);
		expect(b.key === active).toBe(true);
	});
});
