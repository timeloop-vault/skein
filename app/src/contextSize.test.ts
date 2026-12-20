import { describe, expect, it } from "vitest";
import { resolveContextLimit } from "./contextLimits.ts";
import {
	anyOver,
	applyResponse,
	contextLabel,
	formatContextTokens,
	isOverLimit,
	parseTokenCount,
	thresholdDisplay,
	thresholdTextChanged,
} from "./contextSize.ts";
import type { HarnessKey } from "./daemonKeys.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

describe("formatContextTokens", () => {
	it.each([
		[0, "0"],
		[999, "999"],
		[1000, "1k"],
		[1049, "1k"],
		[1050, "1.1k"],
		[1234, "1.2k"],
		[9999, "10k"],
		[10_000, "10k"],
		[142_318, "142k"],
		[999_499, "999k"],
		[999_500, "1M"],
		[1_234_567, "1.2M"],
	])("%i -> %s", (n, out) => {
		expect(formatContextTokens(n)).toBe(out);
	});
});

describe("contextLabel", () => {
	it("formats", () => {
		expect(contextLabel(142_318)).toBe("context 142k");
		expect(contextLabel(999)).toBe("context 999");
	});
});

describe("applyResponse", () => {
	const H1 = hk("h1");
	const tracked = new Set([H1]);
	const row = (tokens: number) => [{ harnessId: "h1", tokens, timestampMs: 0 }];
	const empty = new Map<HarnessKey, number>();
	const one = new Map([[H1, 1]]);

	it("applies the newest request", () => {
		const out = applyResponse(
			TEST_DAEMON,
			empty,
			new Map([[H1, 2]]),
			new Map([[H1, 2]]),
			tracked,
			row(50),
		);
		expect(out.get(hk("h1"))).toBe(50);
	});

	it("drops a response superseded by a newer request", () => {
		const state = new Map([[H1, 90]]);
		const out = applyResponse(TEST_DAEMON, state, new Map([[H1, 2]]), one, tracked, row(10));
		expect(out).toBe(state);
	});

	it("does not re-add an untracked harness", () => {
		const out = applyResponse(TEST_DAEMON, empty, one, one, new Set(), row(50));
		expect(out).toBe(empty);
	});

	it("returns the same state when the value is unchanged", () => {
		const state = new Map([[H1, 50]]);
		expect(applyResponse(TEST_DAEMON, state, one, one, tracked, row(50))).toBe(state);
	});

	it("ignores a row with an empty harness id and still applies the others", () => {
		const rows = [{ harnessId: "", tokens: 7, timestampMs: 0 }, ...row(50)];
		const run = () =>
			applyResponse(TEST_DAEMON, empty, new Map([[H1, 2]]), new Map([[H1, 2]]), tracked, rows);
		expect(run).not.toThrow();
		expect(run().get(H1)).toBe(50);
	});

	it("clears a harness that has no row", () => {
		const out = applyResponse(TEST_DAEMON, new Map([[H1, 9]]), one, one, tracked, []);
		expect(out.has(hk("h1"))).toBe(false);
	});
});

describe("isOverLimit", () => {
	it.each([
		[200_000, undefined, false],
		[200_000, null, false],
		[200_000, 0, false],
		[200_000, -5, false],
		[undefined, 100_000, false],
		[99_999, 100_000, false],
		[100_000, 100_000, true],
		[100_001, 100_000, true],
		[50_000, 100_000, false],
	])("%s vs %s -> %s", (tokens, limit, out) => {
		expect(isOverLimit(tokens, limit)).toBe(out);
	});
});

describe("anyOver", () => {
	const sizes = new Map([
		[hk("a"), 10],
		[hk("b"), 500],
	]);
	const get = (key: HarnessKey) => sizes.get(key);
	const a = { key: hk("a") };
	const b = { key: hk("b") };
	it("is true when one harness is over", () => expect(anyOver([a, b], get, () => 100)).toBe(true));
	it("is false when none is", () =>
		expect(anyOver([a, { key: hk("x") }], get, () => 100)).toBe(false));
	it("is false when off or empty", () => {
		expect(anyOver([b], get, () => null)).toBe(false);
		expect(anyOver([], get, () => 100)).toBe(false);
	});
	it("uses each harness's own limit", () => {
		const rules = [{ pattern: "fast*", limit: 5 }];
		const limitFor = (agent: string | undefined) => resolveContextLimit(agent, rules, 1000);
		// a (10 tokens) is over only under the lower per-agent limit.
		expect(anyOver([{ key: hk("a"), agent: "fast-x" }], get, limitFor)).toBe(true);
		expect(anyOver([{ key: hk("a"), agent: "slow" }], get, limitFor)).toBe(false);
		expect(anyOver([{ key: hk("a") }, { key: hk("b"), agent: "fast-x" }], get, limitFor)).toBe(
			true,
		);
		expect(anyOver([{ key: hk("a") }], get, limitFor)).toBe(false);
	});
});

describe("parseTokenCount", () => {
	it.each([
		["150000", 150_000],
		["150k", 150_000],
		["150K", 150_000],
		["1.2M", 1_200_000],
		["1.2m", 1_200_000],
		[" 150 k ", 150_000],
		["150,000", 150_000],
		["1_200_000", 1_200_000],
		["0.5k", 500],
		[".5m", 500_000],
	])("parses %j as %i", (text, want) => {
		expect(parseTokenCount(text)).toBe(want);
	});

	it("treats empty as off", () => {
		expect(parseTokenCount("")).toBeNull();
		expect(parseTokenCount("  ")).toBeNull();
	});

	it.each([
		"abc",
		"0",
		"0k",
		"-5",
		"1.2.3k",
		"12kk",
		"k",
		"1e5",
		"10x",
		"1,5M",
		"1 5",
		"1,50",
		"1,2345",
		"0.4",
	])("rejects %j", (text) => {
		expect(parseTokenCount(text)).toBe("invalid");
	});
});

describe("thresholdDisplay / thresholdTextChanged", () => {
	it("shows the exact count when compacting would round", () => {
		expect(thresholdDisplay(150_000)).toBe("150k");
		expect(thresholdDisplay(150_500)).toBe("150500");
		expect(thresholdDisplay(1234)).toBe("1234");
		expect(thresholdDisplay(null)).toBe("");
	});

	it("does not treat an untouched field as a change", () => {
		for (const v of [150_000, 150_500, 1234, null, undefined]) {
			expect(thresholdTextChanged(thresholdDisplay(v), v)).toBe(false);
		}
		expect(thresholdTextChanged("160k", 150_000)).toBe(true);
	});
});
