import { describe, expect, it } from "vitest";
import { type HarnessPatchJob, patchSequentially } from "./patchSequentially.ts";

const job = (harnessId: string): HarnessPatchJob => ({ roomId: "r", harnessId, envProfile: "p" });

describe("patchSequentially (#758)", () => {
	it("runs one patch after another, in order", async () => {
		const log: string[] = [];
		await patchSequentially(
			[job("a"), job("b"), job("c")],
			async (j) => {
				log.push(`start ${j.harnessId}`);
				await Promise.resolve();
				log.push(`end ${j.harnessId}`);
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
				if (j.harnessId === "b") throw new Error("refused");
				done.push(j.harnessId);
			},
			(e) => warned.push(e),
		);
		expect(done).toEqual(["a", "c"]);
		expect(warned).toHaveLength(1);
	});
});
