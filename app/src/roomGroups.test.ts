import { describe, expect, it } from "vitest";
import { asDaemonId, type RoomKey, roomKey } from "./daemonKeys.ts";
import {
	allRoomOrder,
	buildStrip,
	type GroupKey,
	groupDisplayName,
	groupKey,
	groupRooms,
	nextActiveAfterClose,
	resolveRowDrop,
	resolveTopDrop,
	roomIsGroupMain,
	segmentId,
	segmentOfRoom,
	topLevelTarget,
} from "./roomGroups.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

const K = (id: string): RoomKey => roomKey(TEST_DAEMON, id);
const GK = (path: string) => `${TEST_DAEMON}/${path}` as GroupKey;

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

describe("groupKey", () => {
	it("is null for a non-git room", () => {
		expect(groupKey(room("a"))).toBeNull();
	});

	it("normalizes backslashes, trailing slash and case", () => {
		const mixed = groupKey(room("a", { repoRoot: "C:\\Repo\\Proj\\" }));
		const plain = groupKey(room("b", { repoRoot: "c:/repo/proj" }));
		expect(mixed).toBe(plain);
		expect(mixed).toBe(GK("c:/repo/proj"));
	});
});

describe("roomIsGroupMain", () => {
	it("is true when the room's own cwd normalizes to the key", () => {
		const key = groupKey(room("main", { repoRoot: "C:/Repo/Proj" }));
		expect(key).not.toBeNull();
		const r = room("main", { repoRoot: "C:/Repo/Proj", cwd: "c:\\repo\\proj\\" });
		expect(roomIsGroupMain(r, key as GroupKey)).toBe(true);
	});

	it("is false for a worktree room whose cwd differs from the key", () => {
		const key = groupKey(room("wt", { repoRoot: "C:/Repo/Proj" }));
		const r = room("wt", { repoRoot: "C:/Repo/Proj", cwd: "C:/Repo/Proj-wt/feature" });
		expect(roomIsGroupMain(r, key as GroupKey)).toBe(false);
	});

	it("is false for a room with no cwd", () => {
		expect(roomIsGroupMain(room("none"), GK("c:/repo/proj"))).toBe(false);
	});
});

describe("buildStrip", () => {
	it("renders a lone main room as a plain tab", () => {
		const r = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const segs = buildStrip([r]);
		expect(segs).toEqual([{ kind: "plain", room: r }]);
	});

	it("renders a non-git room as a plain tab", () => {
		const r = room("solo");
		const segs = buildStrip([r]);
		expect(segs).toEqual([{ kind: "plain", room: r }]);
	});

	it("groups a main with its worktrees, main first, even when main is last in the array", () => {
		const wt1 = room("wt1", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wt2 = room("wt2", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const segs = buildStrip([wt1, wt2, main]);
		expect(segs).toHaveLength(1);
		const seg = segs[0];
		if (seg?.kind !== "group") {
			throw new Error("expected a group segment");
		}
		expect(seg.lead?.id).toBe("main");
		expect(seg.members.map((m) => m.id)).toEqual(["wt1", "wt2"]);
		expect(seg.key).toBe(GK("/repo"));
	});

	it("renders a worktree-only bucket as a placeholder-led group", () => {
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const segs = buildStrip([wt]);
		expect(segs).toEqual([
			{
				kind: "group",
				key: GK("/repo"),
				label: "repo",
				lead: null,
				members: [wt],
			},
		]);
	});

	it("keeps two interleaved repos as contiguous segments in first-appearance order", () => {
		const aMain = room("a-main", { repoRoot: "/a", cwd: "/a" });
		const bMain = room("b-main", { repoRoot: "/b", cwd: "/b" });
		const aWt = room("a-wt", { repoRoot: "/a", cwd: "/a-wt/x" });
		const bWt = room("b-wt", { repoRoot: "/b", cwd: "/b-wt/x" });
		// Array order: a-main, b-main, a-wt, b-wt — first appearance of
		// /a is index 0, first appearance of /b is index 1, so /a's
		// segment sorts before /b's even though a-wt appears after
		// b-main in the array.
		const segs = buildStrip([aMain, bMain, aWt, bWt]);
		expect(segs).toHaveLength(2);
		expect(segs[0]).toMatchObject({ kind: "group", key: GK("/a") });
		expect(segs[1]).toMatchObject({ kind: "group", key: GK("/b") });
		if (segs[0]?.kind === "group") {
			expect(segs[0].members.map((m) => m.id)).toEqual(["a-wt"]);
		}
		if (segs[1]?.kind === "group") {
			expect(segs[1].members.map((m) => m.id)).toEqual(["b-wt"]);
		}
	});

	it("marks a second same-cwd main as a following member, not a second lead", () => {
		const first = room("first", { repoRoot: "/repo", cwd: "/repo" });
		const second = room("second", { repoRoot: "/repo", cwd: "/repo" });
		const segs = buildStrip([first, second]);
		const seg = segs[0];
		if (seg?.kind !== "group") {
			throw new Error("expected a group segment");
		}
		expect(seg.lead?.id).toBe("first");
		expect(seg.members.map((m) => m.id)).toEqual(["second"]);
	});
});

describe("groupDisplayName", () => {
	it("is the main room's own name when main is open", () => {
		const main = room("main", { name: "worker", repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const segs = buildStrip([main, wt]);
		const seg = segs[0];
		if (seg?.kind !== "group") throw new Error("expected a group segment");
		expect(groupDisplayName(seg)).toBe("worker");
	});

	it("falls back to the repo label when main isn't open", () => {
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const segs = buildStrip([wt]);
		const seg = segs[0];
		if (seg?.kind !== "group") throw new Error("expected a group segment");
		expect(groupDisplayName(seg)).toBe(seg.label);
		expect(groupDisplayName(seg)).toBe("repo");
	});

	it("follows a rename of the main room", () => {
		const main = room("main", { name: "old-name", repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const renamed = { ...main, name: "renamed" };
		const segs = buildStrip([renamed, wt]);
		const seg = segs[0];
		if (seg?.kind !== "group") throw new Error("expected a group segment");
		expect(groupDisplayName(seg)).toBe("renamed");
	});
});

describe("segmentId", () => {
	it("is g:<key> for a group and r:<roomId> for a plain tab", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const solo = room("solo");
		const segs = buildStrip([main, wt, solo]);
		expect(segs.map(segmentId)).toEqual([`g:${GK("/repo")}`, `r:${K("solo")}`]);
	});
});

describe("groupRooms", () => {
	it("returns lead + members for a group, the single room for a plain tab", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const segs = buildStrip([main, wt]);
		const seg = segs[0];
		if (!seg) {
			throw new Error("expected a segment");
		}
		expect(groupRooms(seg).map((r) => r.id)).toEqual(["main", "wt"]);

		const solo = room("solo");
		const plainSegs = buildStrip([solo]);
		const plainSeg = plainSegs[0];
		if (!plainSeg) {
			throw new Error("expected a segment");
		}
		expect(groupRooms(plainSeg).map((r) => r.id)).toEqual(["solo"]);
	});
});

describe("allRoomOrder", () => {
	it("walks every room, plain tabs and group leads+members in strip order", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const solo = room("solo");
		const segs = buildStrip([solo, main, wt]);
		expect(allRoomOrder(segs).map((r) => r.id)).toEqual(["solo", "main", "wt"]);
	});

	it("includes a placeholder group's members even with no lead", () => {
		const placeholderWt = room("pwt", { repoRoot: "/other", cwd: "/other-wt/a" });
		const segs = buildStrip([placeholderWt]);
		expect(allRoomOrder(segs).map((r) => r.id)).toEqual(["pwt"]);
	});
});

describe("segmentOfRoom", () => {
	const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
	const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
	const solo = room("solo");
	const segs = buildStrip([main, wt, solo]);

	it("finds a plain room's own segment", () => {
		expect(segmentOfRoom(segs, K("solo"))).toBe(segs[1]);
	});

	it("finds a group by its lead", () => {
		expect(segmentOfRoom(segs, K("main"))).toBe(segs[0]);
	});

	it("finds a group by a member", () => {
		expect(segmentOfRoom(segs, K("wt"))).toBe(segs[0]);
	});

	it("is undefined for an id in no segment", () => {
		expect(segmentOfRoom(segs, K("ghost"))).toBeUndefined();
	});
});

describe("topLevelTarget", () => {
	const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
	const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
	const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
	const solo = room("solo");
	const rooms = [main, wtA, wtB, solo];
	const segs = buildStrip(rooms);
	const groupSeg = segs.find((s) => s.kind === "group");
	const plainSeg = segs.find((s) => s.kind === "plain");
	if (!groupSeg || !plainSeg) {
		throw new Error("expected one group and one plain segment");
	}

	it("a plain tab always targets its own room", () => {
		expect(topLevelTarget(plainSeg, new Map<GroupKey, RoomKey>(), rooms)?.id).toBe("solo");
	});

	it("a group with a valid last-used member targets that member", () => {
		const lastUsed = new Map([[GK("/repo"), K("wtB")]]);
		expect(topLevelTarget(groupSeg, lastUsed, rooms)?.id).toBe("wtB");
	});

	it("a group with a valid last-used lead targets the lead", () => {
		const lastUsed = new Map([[GK("/repo"), K("main")]]);
		expect(topLevelTarget(groupSeg, lastUsed, rooms)?.id).toBe("main");
	});

	it("a stale last-used id (room left the group / closed) falls back to the lead", () => {
		const lastUsed = new Map([[GK("/repo"), K("gone")]]);
		expect(topLevelTarget(groupSeg, lastUsed, rooms)?.id).toBe("main");
	});

	it("no last-used entry falls back to the lead", () => {
		expect(topLevelTarget(groupSeg, new Map<GroupKey, RoomKey>(), rooms)?.id).toBe("main");
	});

	it("a placeholder group (no lead) falls back to its first member", () => {
		const wt = room("wt", { repoRoot: "/other", cwd: "/other-wt/a" });
		const otherRooms = [wt];
		const otherSegs = buildStrip(otherRooms);
		const seg = otherSegs[0];
		if (!seg) {
			throw new Error("expected a segment");
		}
		expect(topLevelTarget(seg, new Map(), otherRooms)?.id).toBe("wt");
	});

	it("a placeholder group with a valid last-used member targets that member", () => {
		const wtX = room("wtX", { repoRoot: "/other", cwd: "/other-wt/x" });
		const wtY = room("wtY", { repoRoot: "/other", cwd: "/other-wt/y" });
		const otherRooms = [wtX, wtY];
		const otherSegs = buildStrip(otherRooms);
		const seg = otherSegs[0];
		if (!seg) {
			throw new Error("expected a segment");
		}
		const lastUsed = new Map([[GK("/other"), K("wtY")]]);
		expect(topLevelTarget(seg, lastUsed, otherRooms)?.id).toBe("wtY");
	});
});

describe("nextActiveAfterClose", () => {
	it("closing a plain room lands on its left neighbour", () => {
		const a = room("a");
		const b = room("b");
		const c = room("c");
		expect(nextActiveAfterClose([a, b, c], K("b"), new Map())?.id).toBe("a");
	});

	it("closing the leftmost plain room falls back to its right neighbour", () => {
		const a = room("a");
		const b = room("b");
		expect(nextActiveAfterClose([a, b], K("a"), new Map())?.id).toBe("b");
	});

	it("closing a member with the lead open lands on the lead", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const rooms = [main, wtA, wtB];
		expect(nextActiveAfterClose(rooms, K("wtB"), new Map())?.id).toBe("main");
	});

	it("closing a member with no lead open lands on the left member", () => {
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const wtC = room("wtC", { repoRoot: "/repo", cwd: "/repo-wt/c" });
		const rooms = [wtA, wtB, wtC];
		expect(nextActiveAfterClose(rooms, K("wtB"), new Map())?.id).toBe("wtA");
	});

	it("closing the first member with no lead open falls back to the right member", () => {
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const rooms = [wtA, wtB];
		expect(nextActiveAfterClose(rooms, K("wtA"), new Map())?.id).toBe("wtB");
	});

	it("closing the lead lands on the first member", () => {
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const rooms = [main, wtA, wtB];
		expect(nextActiveAfterClose(rooms, K("main"), new Map())?.id).toBe("wtA");
	});

	it("closing the last open room of a group hops to the adjacent segment", () => {
		const solo = room("solo");
		const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const rooms = [solo, wt];
		expect(nextActiveAfterClose(rooms, K("wt"), new Map())?.id).toBe("solo");
	});

	it("an adjacent group segment honours lastUsedByGroup", () => {
		const solo = room("solo");
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const wtB = room("wtB", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const rooms = [solo, main, wtA, wtB];
		const lastUsed = new Map([[GK("/repo"), K("wtB")]]);
		expect(nextActiveAfterClose(rooms, K("solo"), lastUsed)?.id).toBe("wtB");
	});

	it("a stale lastUsedByGroup entry falls back to that group's lead", () => {
		const solo = room("solo");
		const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
		const wtA = room("wtA", { repoRoot: "/repo", cwd: "/repo-wt/a" });
		const rooms = [solo, main, wtA];
		const lastUsed = new Map([[GK("/repo"), K("gone")]]);
		expect(nextActiveAfterClose(rooms, K("solo"), lastUsed)?.id).toBe("main");
	});

	it("closing the only room leaves nothing to land on", () => {
		const solo = room("solo");
		expect(nextActiveAfterClose([solo], K("solo"), new Map())).toBeNull();
	});

	it("falls back to the first other room when the closed id isn't in any segment", () => {
		const a = room("a");
		const b = room("b");
		expect(nextActiveAfterClose([a, b], K("ghost"), new Map())?.id).toBe("a");
	});
});

describe("ungrouped rooms (#418)", () => {
	const main = room("main", { repoRoot: "/repo", cwd: "/repo" });
	const wt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });

	it("keeps a mismatched worktree room out of the group of the repo now at its path", () => {
		const segs = buildStrip([main, wt], new Set([K("wt")]));
		expect(segs).toEqual([
			{ kind: "plain", room: main },
			{ kind: "plain", room: wt },
		]);
	});

	it("keeps a mismatched main room plain, leaving its former worktree without a lead", () => {
		const segs = buildStrip([main, wt], new Set([K("main")]));
		expect(segs.map((s) => s.kind)).toEqual(["plain", "group"]);
		const grp = segs[1];
		expect(grp?.kind === "group" && grp.lead).toBeNull();
	});

	it("an empty set behaves like no set", () => {
		expect(buildStrip([main, wt], new Set())).toEqual(buildStrip([main, wt]));
	});

	it("resolveTopDrop honours the ungrouped set", () => {
		const out = resolveTopDrop(
			[main, wt],
			`r:${K("wt")}`,
			`r:${K("main")}`,
			"before",
			new Set([K("wt")]),
		);
		expect(out.map((r) => r.id)).toEqual(["wt", "main"]);
	});
});

describe("two daemons (#986)", () => {
	const dB = asDaemonId("d-b");
	const onB = (id: string, opts: Partial<Room> = {}) => room(id, { ...roomKeys(id, dB), ...opts });
	const kb = (id: string): RoomKey => roomKey(dB, id);
	const gkb = (path: string) => `${dB}/${path}` as GroupKey;

	// Same room ids and the same repo paths on both daemons.
	const aMain = room("main", { repoRoot: "/repo", cwd: "/repo" });
	const aWt = room("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
	const bMain = onB("main", { repoRoot: "/repo", cwd: "/repo" });
	const bWt = onB("wt", { repoRoot: "/repo", cwd: "/repo-wt/a" });
	const rooms = [aMain, aWt, bMain, bWt];

	it("gives the same repoRoot on two daemons two groups, each with its own lead", () => {
		const segs = buildStrip(rooms);
		expect(segs).toHaveLength(2);
		expect(segs.map((sg) => (sg.kind === "group" ? sg.key : null))).toEqual([
			GK("/repo"),
			gkb("/repo"),
		]);
		const [first, second] = segs;
		if (first?.kind !== "group" || second?.kind !== "group") throw new Error("two groups");
		expect(first.lead).toBe(aMain);
		expect(first.members).toEqual([aWt]);
		expect(second.lead).toBe(bMain);
		expect(second.members).toEqual([bWt]);
	});

	it("lists the same room id twice, with different keys, in allRoomOrder", () => {
		const order = allRoomOrder(buildStrip(rooms));
		expect(order.map((r) => r.id)).toEqual(["main", "wt", "main", "wt"]);
		expect(order.map((r) => r.key)).toEqual([K("main"), K("wt"), kb("main"), kb("wt")]);
	});

	it("finds the right segment for a key on either daemon", () => {
		const segs = buildStrip(rooms);
		expect(segmentOfRoom(segs, K("wt"))).toBe(segs[0]);
		expect(segmentOfRoom(segs, kb("wt"))).toBe(segs[1]);
		expect(segmentOfRoom(segs, kb("main"))).toBe(segs[1]);
	});

	it("keeps a lone worktree room on each daemon in its own placeholder group", () => {
		const segs = buildStrip([aWt, bWt]);
		expect(segs).toHaveLength(2);
		expect(segs.map(segmentId)).toEqual([`g:${GK("/repo")}`, `g:${gkb("/repo")}`]);
	});

	it("roomIsGroupMain only matches the group's own daemon", () => {
		expect(roomIsGroupMain(bMain, GK("/repo"))).toBe(false);
		expect(roomIsGroupMain(bMain, gkb("/repo"))).toBe(true);
	});

	it("topLevelTarget follows the last-used room of that daemon's group", () => {
		const segs = buildStrip(rooms);
		const second = segs[1];
		if (!second) throw new Error("expected a segment");
		const lastUsed = new Map([[gkb("/repo"), kb("wt")]]);
		expect(topLevelTarget(second, lastUsed, rooms)).toBe(bWt);
		// A last-used key from the other daemon is not a member: lead wins.
		const stale = new Map([[gkb("/repo"), K("wt")]]);
		expect(topLevelTarget(second, stale, rooms)).toBe(bMain);
	});

	it("closing a room does not land on the other daemon's room of the same id", () => {
		expect(nextActiveAfterClose(rooms, K("wt"), new Map())).toBe(aMain);
		expect(nextActiveAfterClose(rooms, kb("wt"), new Map())).toBe(bMain);
	});

	it("an ungrouped key ungroups only that daemon's room", () => {
		const segs = buildStrip(rooms, new Set([kb("wt")]));
		expect(segs.map((sg) => sg.kind)).toEqual(["group", "plain", "plain"]);
	});

	it("refuses a top drop between segments of different daemons", () => {
		const first = `g:${GK("/repo")}`;
		const second = `g:${gkb("/repo")}`;
		expect(resolveTopDrop(rooms, first, second, "after")).toBe(rooms);
		expect(resolveTopDrop(rooms, second, first, "before")).toBe(rooms);
	});

	it("a same-daemon top drop moves only that daemon's rooms in the order", () => {
		const p = room("p");
		const q = onB("q");
		const mixed = [p, q, aMain, aWt, bMain, bWt];
		const out = resolveTopDrop(mixed, `r:${K("p")}`, `g:${GK("/repo")}`, "after");
		expect(out.filter((r) => r.daemon === TEST_DAEMON).map((r) => r.id)).toEqual([
			"main",
			"wt",
			"p",
		]);
		expect(out.filter((r) => r.daemon === dB).map((r) => r.id)).toEqual(["q", "main", "wt"]);
	});

	it("refuses a row drop onto a member of another daemon's group", () => {
		const aWt2 = room("wt2", { repoRoot: "/repo", cwd: "/repo-wt/b" });
		const set = [aMain, aWt, aWt2, bMain, bWt];
		expect(resolveRowDrop(set, K("wt"), kb("wt"), "before")).toBe(set);
		expect(resolveRowDrop(set, K("wt2"), K("wt"), "before").map((r) => r.key)).toEqual([
			K("main"),
			K("wt2"),
			K("wt"),
			kb("main"),
			kb("wt"),
		]);
	});
});
