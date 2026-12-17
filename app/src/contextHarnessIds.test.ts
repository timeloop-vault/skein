import { describe, expect, it } from "vitest";
import { contextHarnessRefs } from "./contextHarnessIds.ts";
import { hk } from "./phaseTestSupport.ts";
import type { Room } from "./types.ts";

const room = (kinds: string[], prefix: string, agent?: string) =>
	({
		harnesses: kinds.map((k, i) => ({ key: hk(`${prefix}${i}`), kind: k, agent })),
	}) as unknown as Pick<Room, "harnesses">;

describe("contextHarnessRefs", () => {
	it("keeps only claude and opencode harnesses, across rooms", () => {
		const refs = contextHarnessRefs([
			room(["claude", "shell", "files"], "a"),
			room(["opencode", "copilot"], "b"),
		]);
		expect(refs.map((r) => r.key)).toEqual([hk("a0"), hk("b0")]);
	});

	it("carries the agent", () => {
		expect(contextHarnessRefs([room(["claude"], "a", "fast")])).toEqual([
			{ key: hk("a0"), agent: "fast" },
		]);
	});

	it("is empty when nothing reports a size", () => {
		expect(contextHarnessRefs([room(["shell"], "a")])).toEqual([]);
	});
});
