import { describe, expect, it, vi } from "vitest";
import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import {
	clickTargetKeys,
	jumpToKeys,
	resolveKeyedTarget,
	shouldDrainOnClickEvent,
} from "./osNotifyClick.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

const OTHER = asDaemonId("d-other");

const room = (id: string, harnessIds: string[], daemon = TEST_DAEMON): Room => ({
	id,
	...roomKeys(id, daemon),
	name: id,
	task: "",
	status: "idle",
	badge: 0,
	harnesses: harnessIds.map((hid) => ({
		id: hid,
		...harnessKeys(hid, daemon),
		kind: "claude",
		name: hid,
		status: "idle",
		model: "",
		tokens: "",
	})),
	activeHarnessId: harnessIds[0] ?? "",
});

const target = (daemon = TEST_DAEMON, r = "r1", h: string | null = "h1") => ({
	room: roomKey(daemon, r),
	harness: h === null ? null : harnessKey(daemon, h),
});

describe("resolveKeyedTarget", () => {
	it("reports not found when the room was closed and deleted since the banner fired", () => {
		const rooms = [room("r1", ["h1"])];
		expect(resolveKeyedTarget(rooms, target(TEST_DAEMON, "gone"))).toEqual({ found: false });
	});

	it("finds the room and confirms the harness still belongs to it", () => {
		const rooms = [room("r1", ["h1", "h2"])];
		expect(resolveKeyedTarget(rooms, target(TEST_DAEMON, "r1", "h2"))).toEqual({
			found: true,
			hasHarness: true,
		});
	});

	it("finds the room but reports the harness gone", () => {
		const rooms = [room("r1", ["h1"])];
		expect(resolveKeyedTarget(rooms, target(TEST_DAEMON, "r1", "deleted"))).toEqual({
			found: true,
			hasHarness: false,
		});
	});

	it("a room gone on its own daemon is gone even if another daemon has the same id", () => {
		const rooms = [room("r1", ["h1"], TEST_DAEMON)];
		expect(resolveKeyedTarget(rooms, target(OTHER))).toEqual({ found: false });
	});

	it("a harness gone on its own daemon is gone even if the other daemon's room has it", () => {
		const rooms = [room("r1", ["h1"], TEST_DAEMON), room("r1", [], OTHER)];
		expect(resolveKeyedTarget(rooms, target(OTHER))).toEqual({ found: true, hasHarness: false });
	});
});

describe("jumpToKeys", () => {
	it("a click on B's notification jumps to B's room although A has the same ids", async () => {
		const rooms = [room("r1", ["h1"], TEST_DAEMON), room("r1", ["h1"], OTHER)];
		const unarchive = vi.fn(async (_r: unknown) => {});
		const switchRoom = vi.fn();
		const select = vi.fn();
		const t = target(OTHER);
		jumpToKeys(
			{
				roomsRef: { current: rooms },
				unarchiveRoomRef: { current: unarchive },
				switchRoomRef: { current: switchRoom },
				selectHarnessRef: { current: select },
			},
			t,
		);
		expect(unarchive).toHaveBeenCalledWith(t.room);
		await Promise.resolve();
		await Promise.resolve();
		expect(switchRoom).toHaveBeenCalledWith(t.room);
		expect(select).toHaveBeenCalledWith(t.room, t.harness);
		expect(t.room).not.toBe(roomKey(TEST_DAEMON, "r1"));
	});
});

describe("clickTargetKeys", () => {
	it("names the daemon it carries", () => {
		expect(clickTargetKeys({ daemon: OTHER, roomId: "r1", harnessId: "h1" }, TEST_DAEMON)).toEqual(
			target(OTHER, "r1", "h1"),
		);
	});

	it("a target without a daemon resolves to the local daemon", () => {
		const expected = target(TEST_DAEMON, "r1", "h1");
		expect(clickTargetKeys({ roomId: "r1", harnessId: "h1" }, TEST_DAEMON)).toEqual(expected);
		expect(clickTargetKeys({ daemon: null, roomId: "r1", harnessId: "h1" }, TEST_DAEMON)).toEqual(
			expected,
		);
	});

	it("is null when no daemon can be named or the ids are empty or malformed", () => {
		expect(clickTargetKeys({ roomId: "r1", harnessId: "h1" }, null)).toBeNull();
		expect(
			clickTargetKeys({ daemon: "a/b", roomId: "r1", harnessId: "h1" }, TEST_DAEMON),
		).toBeNull();
		expect(clickTargetKeys({ roomId: "", harnessId: "h1" }, TEST_DAEMON)).toBeNull();
	});
});

describe("shouldDrainOnClickEvent", () => {
	it("ignores the event while rooms aren't loaded yet — the post-load drain owns it", () => {
		expect(shouldDrainOnClickEvent(false)).toBe(false);
	});

	it("drains once rooms have loaded", () => {
		expect(shouldDrainOnClickEvent(true)).toBe(true);
	});
});
