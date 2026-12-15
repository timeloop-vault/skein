import { describe, expect, it } from "vitest";
import type { Room } from "./types.ts";
import { waitForHarness } from "./waitForHarness.ts";

const room = (harnessIds: string[]) =>
	({ id: "r", harnesses: harnessIds.map((id) => ({ id })) }) as unknown as Room;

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
		expect(await waitForHarness(() => [room(["a"])], "r", "a", 100, clock())).toBe(true);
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
		expect(await waitForHarness(() => rooms, "r", "b", 1000, deps)).toBe(true);
	});

	it("gives up after the timeout", async () => {
		expect(await waitForHarness(() => [room(["a"])], "r", "b", 100, clock())).toBe(false);
	});

	it("is false for a missing room", async () => {
		expect(await waitForHarness(() => [], "r", "a", 50, clock())).toBe(false);
	});
});
