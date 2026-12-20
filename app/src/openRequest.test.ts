import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { decideOpen, linkNoticeToast, type OpenTarget } from "./openRequest.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";

const A = TEST_DAEMON;
const B = asDaemonId("d-other");

const room = (id: string, daemon = A): Room => ({
	id,
	...roomKeys(id, daemon),
	name: id,
	task: "",
	status: "idle",
	badge: 0,
	harnesses: [],
	activeHarnessId: "",
});

const at = (roomIds: string[], archived = false): OpenTarget => ({
	kind: "room",
	roomIds,
	archived,
	folder: "/code/repo",
});

describe("decideOpen", () => {
	it("focuses the best-ranked room", () => {
		const rooms = [room("a"), room("b")];
		expect(decideOpen(at(["b", "a"]), rooms, null, A)).toEqual({
			kind: "focus",
			room: roomKey(A, "b"),
		});
	});

	it("keeps you in the room you are in when it shares the folder", () => {
		const rooms = [room("a"), room("b")];
		expect(decideOpen(at(["a", "b"]), rooms, roomKey(A, "b"), A)).toEqual({
			kind: "focus",
			room: roomKey(A, "b"),
		});
	});

	it("does not stay in the same room id of another daemon", () => {
		const rooms = [room("a"), room("b"), room("b", B)];
		expect(decideOpen(at(["a", "b"]), rooms, roomKey(B, "b"), A)).toEqual({
			kind: "focus",
			room: roomKey(A, "a"),
		});
	});

	it("does not prefer the current room when it is not one of the owners", () => {
		const rooms = [room("a"), room("elsewhere")];
		expect(decideOpen(at(["a"]), rooms, roomKey(A, "elsewhere"), A)).toEqual({
			kind: "focus",
			room: roomKey(A, "a"),
		});
	});

	it("keys a folder match with the local daemon, never another daemon's room", () => {
		const rooms = [room("a", B)];
		expect(decideOpen(at(["a"]), rooms, null, A)).toEqual({
			kind: "newRoom",
			folder: "/code/repo",
		});
		expect(decideOpen(at(["a"]), [room("a", B), room("a")], null, A)).toEqual({
			kind: "focus",
			room: roomKey(A, "a"),
		});
	});

	it("never focuses a remote room whose bare id equals the resolved one (#991)", () => {
		const remoteOnly = [room("a", B)];
		expect(decideOpen(at(["a"]), remoteOnly, roomKey(B, "a"), A)).toEqual({
			kind: "newRoom",
			folder: "/code/repo",
		});
		// An active remote room does not capture the target; the local owner wins.
		const both = [room("a", B), room("a")];
		expect(decideOpen(at(["a"]), both, roomKey(B, "a"), A)).toEqual({
			kind: "focus",
			room: roomKey(A, "a"),
		});
	});

	it("skips owners deleted since Rust resolved, then falls back to New room", () => {
		const rooms = [room("b")];
		expect(decideOpen(at(["gone", "b"]), rooms, null, A)).toEqual({
			kind: "focus",
			room: roomKey(A, "b"),
		});
		expect(decideOpen(at(["gone"]), rooms, null, A)).toEqual({
			kind: "newRoom",
			folder: "/code/repo",
		});
		expect(decideOpen(at(["b"]), rooms, null, null)).toMatchObject({ kind: "newRoom" });
	});

	it("passes New room and missing targets straight through", () => {
		expect(decideOpen({ kind: "newRoom", folder: "/x" }, [], null, A)).toEqual({
			kind: "newRoom",
			folder: "/x",
		});
		expect(decideOpen({ kind: "missing", path: "/nope" }, [], null, A)).toEqual({
			kind: "missing",
			path: "/nope",
		});
	});
});

describe("decideOpen jump", () => {
	const withHarness = (id: string, harnessId: string, daemon = A, archived = false): Room => ({
		...room(id, daemon),
		...(archived ? { archived: Date.now() } : {}),
		harnesses: [{ id: harnessId, ...harnessKeys(harnessId, daemon) } as Room["harnesses"][number]],
	});
	const jump = (
		roomId: string,
		harnessId: string | null,
		daemon: string | null = null,
	): OpenTarget => ({ kind: "jump", roomId, harnessId, daemon });

	it("jumps to a known room and harness with no notice", () => {
		expect(decideOpen(jump("r", "h"), [withHarness("r", "h")], null, A)).toEqual({
			kind: "jump",
			room: roomKey(A, "r"),
			harness: harnessKey(A, "h"),
			notice: null,
		});
	});

	it("jumps to a known room when no harness is named", () => {
		expect(decideOpen(jump("r", null), [withHarness("r", "h")], null, A)).toMatchObject({
			kind: "jump",
			harness: null,
			notice: null,
		});
	});

	it("reports an unknown room", () => {
		expect(decideOpen(jump("gone", "h"), [withHarness("r", "h")], null, A)).toMatchObject({
			notice: "roomGone",
		});
	});

	it("reports a known room whose harness is gone", () => {
		expect(decideOpen(jump("r", "old"), [withHarness("r", "h")], null, A)).toMatchObject({
			room: roomKey(A, "r"),
			notice: "harnessGone",
		});
	});

	it("jumps into an archived room (the jump reopens it)", () => {
		expect(decideOpen(jump("r", "h"), [withHarness("r", "h", A, true)], null, A)).toMatchObject({
			kind: "jump",
			notice: null,
		});
	});

	describe("two daemons holding the same room and harness ids", () => {
		const both = [withHarness("r", "h", A), withHarness("r", "h", B)];

		it("a jump naming B opens B's room and harness", () => {
			expect(decideOpen(jump("r", "h", "d-other"), both, null, A)).toEqual({
				kind: "jump",
				room: roomKey(B, "r"),
				harness: harnessKey(B, "h"),
				notice: null,
			});
		});

		it("a jump with no daemon opens the local daemon's", () => {
			expect(decideOpen(jump("r", "h", null), both, null, A)).toEqual({
				kind: "jump",
				room: roomKey(A, "r"),
				harness: harnessKey(A, "h"),
				notice: null,
			});
		});

		it("a jump naming B reads roomGone when only A has the room", () => {
			expect(
				decideOpen(jump("r", "h", "d-other"), [withHarness("r", "h", A)], null, A),
			).toMatchObject({
				notice: "roomGone",
			});
		});

		it("a harness that exists only on A's copy reads harnessGone for B", () => {
			const rooms = [withHarness("r", "h", A), { ...withHarness("r", "x", B) }];
			expect(decideOpen(jump("r", "h", "d-other"), rooms, null, A)).toMatchObject({
				room: roomKey(B, "r"),
				notice: "harnessGone",
			});
		});

		it("an unknown daemon reads roomGone", () => {
			expect(decideOpen(jump("r", "h", "d-nobody"), both, null, A)).toMatchObject({
				notice: "roomGone",
			});
			expect(decideOpen(jump("r", "h", "bad/id"), both, null, A)).toMatchObject({
				room: null,
				notice: "roomGone",
			});
		});

		it("a local jump before the local daemon is known reads roomGone", () => {
			expect(decideOpen(jump("r", "h", null), both, null, null)).toMatchObject({
				room: null,
				notice: "roomGone",
			});
		});
	});

	it("words the toasts", () => {
		expect(linkNoticeToast("roomGone", undefined, 1, 0.5).message).toBe(
			"Skein link: that room no longer exists",
		);
		expect(linkNoticeToast("harnessGone", room("r"), 1, 0.5)).toMatchObject({
			room: room("r").key,
			harness: null,
			state: "info",
			message: "Skein link: that harness no longer exists",
		});
	});
});
