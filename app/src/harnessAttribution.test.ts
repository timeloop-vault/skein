import { describe, expect, it } from "vitest";
import { harnessKey } from "./daemonKeys.ts";
import { resolveHarnessKind } from "./harnessAttribution.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import type { HarnessKind } from "./types.ts";

const hk = (id: string) => harnessKey(TEST_DAEMON, id);
const current = new Map<ReturnType<typeof hk>, HarnessKind>([[hk("h1"), "opencode"]]);

describe("resolveHarnessKind", () => {
	it("stored valid kind wins over a current harness of another kind", () => {
		expect(resolveHarnessKind("claude", hk("h1"), current)).toBe("claude");
	});
	it("null stored + current harness gives the current kind", () => {
		expect(resolveHarnessKind(null, hk("h1"), current)).toBe("opencode");
		expect(resolveHarnessKind(undefined, hk("h1"), [{ key: hk("h1"), kind: "files" }])).toBe(
			"files",
		);
	});
	it("null stored + unknown id is unknown", () => {
		expect(resolveHarnessKind(null, hk("gone"), current)).toBeNull();
	});
	it("unrecognised stored + unknown id is unknown", () => {
		expect(resolveHarnessKind("nonsense", hk("gone"), current)).toBeNull();
	});
	it("the same bare id on another daemon is a different harness", () => {
		const other = harnessKey("d-other" as typeof TEST_DAEMON, "h1");
		expect(resolveHarnessKind(null, other, current)).toBeNull();
	});
	it("unrecognised stored + current harness gives the current kind", () => {
		expect(resolveHarnessKind("nonsense", hk("h1"), current)).toBe("opencode");
	});
});
