import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { harnessKeys, roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Room } from "./types.ts";
import { waitForHarness } from "./waitForHarness.ts";

const room = (harnessIds: string[]) =>
	({
		id: "r",
		...roomKeys("r"),
		harnesses: harnessIds.map((id) => ({ id, ...harnessKeys(id) })),
	}) as unknown as Room;

const R = roomKey(TEST_DAEMON, "r");
const H = (id: string) => harnessKey(TEST_DAEMON, id);

function clock() {
	let t = 0;
	return {
		now: () => t,
		sleep: async (ms: number) => {
			t += ms;
		},
	};
}

describe("waitForHarness", () => {
	it("resolves true at once when present", async () => {
		expect(await waitForHarness(() => [room(["a"])], R, H("a"), 100, clock())).toBe(true);
	});

	it("waits until the record appears", async () => {
		const c = clock();
		let rooms = [room(["a"])];
		const deps = {
			now: c.now,
			sleep: async (ms: number) => {
				await c.sleep(ms);
				if (c.now() >= 50) rooms = [room(["a", "b"])];
			},
		};
		expect(await waitForHarness(() => rooms, R, H("b"), 1000, deps)).toBe(true);
	});

	it("gives up after the timeout", async () => {
		expect(await waitForHarness(() => [room(["a"])], R, H("b"), 100, clock())).toBe(false);
	});

	it("does not take the same ids on another daemon for the record", async () => {
		const other = asDaemonId("d-b");
		const rooms = [{ ...room(["a"]), ...roomKeys("r", other) } as Room];
		expect(await waitForHarness(() => rooms, R, H("a"), 50, clock())).toBe(false);
	});

	it("is false for a missing room", async () => {
		expect(await waitForHarness(() => [], R, H("a"), 50, clock())).toBe(false);
	});
});
