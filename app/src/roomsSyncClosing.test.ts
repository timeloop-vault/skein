import { afterEach, describe, expect, it } from "vitest";
import { clearClosing, isClosing, markClosing, unmarkClosing } from "./closingHarnesses.ts";
import type { RoomMutation } from "./roomMutations.ts";
import { createRoomsSync } from "./roomsSync.ts";
import type { Harness, Room } from "./types.ts";

const harness = (id: string, badge = 0): Harness =>
	({ id, kind: "shell", name: id, pendingNotifications: badge }) as unknown as Harness;
const room = (name: string, hs: Harness[]): Room =>
	({
		id: "r",
		name,
		task: "",
		status: "idle",
		badge: 0,
		harnesses: hs,
		activeHarnessId: "a",
	}) as unknown as Room;
const settle = async () => {
	for (let i = 0; i < 5; i++) await new Promise<void>((r) => setTimeout(r, 0));
};

function setup(initial: Room[]) {
	const sent: RoomMutation[][] = [];
	const sync = createRoomsSync({
		clientId: "me",
		apply: async (m) => {
			sent.push(m);
			return { skipped: [] };
		},
		flushDaemon: async () => {},
	});
	sync.setBaseline(initial);
	return { sent, sync };
}

afterEach(clearClosing);

describe("rooms sync and closing harnesses (#758)", () => {
	it("does not send a putHarness for a closing harness, but sends the rest", async () => {
		const start = room("r", [harness("a"), harness("b")]);
		const { sent, sync } = setup([start]);
		markClosing("b");
		sync.update([room("renamed", [harness("a"), harness("b", 3)])]);
		await settle();
		expect(sent).toHaveLength(1);
		expect(sent[0]?.map((m) => m.type)).toEqual(["updateRoom"]);
	});

	it("sends nothing and does not loop when only the closing harness changed", async () => {
		const { sent, sync } = setup([room("r", [harness("a"), harness("b")])]);
		markClosing("b");
		sync.update([room("r", [harness("a"), harness("b", 3)])]);
		await settle();
		expect(sent).toHaveLength(0);
	});

	it("keeps the dropped edit pending: a failed close syncs it later", async () => {
		const { sent, sync } = setup([room("r", [harness("a"), harness("b")])]);
		markClosing("b");
		sync.update([room("r2", [harness("a"), harness("b", 3)])]);
		await settle();
		expect(sent).toHaveLength(1);
		unmarkClosing("b");
		sync.update([room("r2", [harness("a"), harness("b", 3)])]);
		await settle();
		expect(sent).toHaveLength(2);
		expect(sent[1]?.map((m) => m.type)).toEqual(["putHarness"]);
	});

	it("prunes the entry once the harness is gone from state", async () => {
		const { sync } = setup([room("r", [harness("a"), harness("b")])]);
		markClosing("b");
		sync.update([room("r", [harness("a")])]);
		await settle();
		expect(isClosing("b")).toBe(false);
	});

	it("drain and flush settle with a marked id and send no putHarness for it", async () => {
		const { sent, sync } = setup([room("r", [harness("a"), harness("y")])]);
		markClosing("y");
		sync.update([room("r", [harness("a"), harness("y", 3)])]);
		const settled = Promise.all([sync.drain(), sync.flush()]).then(() => "done");
		const timeout = new Promise<string>((r) => setTimeout(() => r("timeout"), 1000));
		expect(await Promise.race([settled, timeout])).toBe("done");
		expect(sent).toHaveLength(0);
	});

	it("the echo that removes a closing harness leaves nothing to send, then prunes the id", async () => {
		const { sent, sync } = setup([room("r", [harness("a"), harness("y")])]);
		markClosing("y");
		const edited = [room("r", [harness("a"), harness("y", 3)])];
		sync.update(edited);
		await settle();
		const rebase = sync.remote({
			origin: "other",
			changes: [{ type: "roomPut", room: room("r", [harness("a")]) }],
		});
		expect(rebase).not.toBeNull();
		const after = rebase?.(edited) ?? edited;
		expect(after[0]?.harnesses.map((h) => h.id)).toEqual(["a"]);
		sync.update(after);
		await settle();
		expect(sent).toHaveLength(0);
		expect(isClosing("y")).toBe(false);
	});
});
