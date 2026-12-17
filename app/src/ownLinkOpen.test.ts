import { describe, expect, it, vi } from "vitest";
import { harnessKey, roomKey } from "./daemonKeys.ts";
import { decideOpen, type OpenTarget } from "./openRequest.ts";
import { jumpToKeys, type KeyedJumpDeps } from "./osNotifyClick.ts";
import { linkOpener, type OwnLinkDeps, openOwnLink } from "./ownLinkOpen.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

const room = (id: string, harnessIds: string[], archived = false): Room =>
	({
		id,
		...roomKeys(id),
		harnesses: harnessIds.map((h) => ({ id: h, ...harnessKeys(h) })),
		...(archived ? { archived: 1 } : {}),
	}) as unknown as Room;

const SCHEMES = ["skein-dev"];

function deps(target: OpenTarget | null | Error, withHandler = true) {
	const handler = vi.fn(async (_t: OpenTarget) => {});
	const d: OwnLinkDeps = {
		resolve: vi.fn(async () => {
			if (target instanceof Error) throw target;
			return target;
		}),
		handler: () => (withHandler ? handler : null),
	};
	return { d, handler };
}

describe("linkOpener", () => {
	it("opens the build's own scheme in Skein", () => {
		expect(linkOpener("skein-dev://room/r1", SCHEMES)).toBe("skein");
	});
	it("leaves https and other skein-* builds to the OS", () => {
		expect(linkOpener("https://example.com/a", SCHEMES)).toBe("os");
		expect(linkOpener("skein://room/r1", SCHEMES)).toBe("os");
		expect(linkOpener("skein-local://room/r1", SCHEMES)).toBe("os");
	});
});

describe("openOwnLink", () => {
	it("hands a room link to the handler as a jump", async () => {
		const jump: OpenTarget = { kind: "jump", roomId: "r1", harnessId: null, daemon: "d-b" };
		const { d, handler } = deps(jump);
		await openOwnLink("skein-dev://room/r1", d);
		expect(handler).toHaveBeenCalledWith(jump);
	});

	it("hands a room+harness link through unchanged", async () => {
		const jump: OpenTarget = { kind: "jump", roomId: "r1", harnessId: "h1", daemon: null };
		const { d, handler } = deps(jump);
		await openOwnLink("skein-dev://room/r1/harness/h1", d);
		expect(handler).toHaveBeenCalledWith(jump);
	});

	it("does nothing for a malformed link (resolver returns null)", async () => {
		const { d, handler } = deps(null);
		await openOwnLink("skein-dev://bogus", d);
		expect(handler).not.toHaveBeenCalled();
	});

	it("warns and does nothing with no handler registered", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const { d } = deps({ kind: "jump", roomId: "r1", harnessId: null, daemon: null }, false);
		await openOwnLink("skein-dev://room/r1", d);
		expect(d.resolve).not.toHaveBeenCalled();
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});

	it("warns and does not throw when the resolver fails", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const { d, handler } = deps(new Error("boom"));
		await expect(openOwnLink("skein-dev://room/r1", d)).resolves.toBeUndefined();
		expect(handler).not.toHaveBeenCalled();
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});
});

describe("what the shared action does with a resolved link", () => {
	const jump = (roomId: string, harnessId: string | null): OpenTarget => ({
		kind: "jump",
		roomId,
		harnessId,
		daemon: null,
	});
	const decide = (t: OpenTarget, rooms: Room[]) => decideOpen(t, rooms, null, TEST_DAEMON);

	it("an archived room is a plain jump; jumpToKeys reopens it", async () => {
		const rooms = [room("r1", ["h1"], true)];
		const action = decide(jump("r1", "h1"), rooms);
		expect(action).toMatchObject({ kind: "jump", notice: null });

		const unarchive = vi.fn(async (_room: unknown) => {});
		const switchRoom = vi.fn();
		const select = vi.fn();
		const jd = {
			roomsRef: { current: rooms },
			unarchiveRoomRef: { current: unarchive },
			switchRoomRef: { current: switchRoom },
			selectHarnessRef: { current: select },
		} as unknown as KeyedJumpDeps;
		const r = roomKey(TEST_DAEMON, "r1");
		jumpToKeys(jd, { room: r, harness: harnessKey(TEST_DAEMON, "h1") });
		expect(unarchive).toHaveBeenCalledWith(r);
		await Promise.resolve();
		await Promise.resolve();
		expect(switchRoom).toHaveBeenCalledWith(r);
		expect(select).toHaveBeenCalledWith(r, harnessKey(TEST_DAEMON, "h1"));
	});

	it("an unknown room reads roomGone", () => {
		expect(decide(jump("nope", null), [room("r1", [])])).toMatchObject({
			kind: "jump",
			notice: "roomGone",
		});
	});

	it("an unknown harness reads harnessGone", () => {
		expect(decide(jump("r1", "zz"), [room("r1", ["h1"])])).toMatchObject({
			notice: "harnessGone",
		});
	});
});
