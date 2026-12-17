import { describe, expect, it } from "vitest";
import { harnessKey, roomKey, splitHarnessKey } from "./daemonKeys.ts";
import { type HarnessPatchJob, patchSequentially } from "./patchSequentially.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const job = (harnessId: string): HarnessPatchJob => ({
	room: roomKey(TEST_DAEMON, "r"),
	harness: harnessKey(TEST_DAEMON, harnessId),
	envProfile: "p",
});
const bare = (j: HarnessPatchJob) => splitHarnessKey(j.harness).harnessId;

describe("patchSequentially (#758)", () => {
	it("runs one patch after another, in order", async () => {
		const log: string[] = [];
		await patchSequentially(
			[job("a"), job("b"), job("c")],
			async (j) => {
				log.push(`start ${bare(j)}`);
				await Promise.resolve();
				log.push(`end ${bare(j)}`);
			},
			() => {},
		);
		expect(log).toEqual(["start a", "end a", "start b", "end b", "start c", "end c"]);
	});

	it("warns on a failure and carries on", async () => {
		const done: string[] = [];
		const warned: unknown[] = [];
		await patchSequentially(
			[job("a"), job("b"), job("c")],
			async (j) => {
				if (bare(j) === "b") throw new Error("refused");
				done.push(bare(j));
			},
			(e) => warned.push(e),
		);
		expect(done).toEqual(["a", "c"]);
		expect(warned).toHaveLength(1);
	});
});
