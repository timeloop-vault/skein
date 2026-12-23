import { describe, expect, it } from "vitest";
import type { ContextSizeRow } from "./contextSize.ts";
import { asDaemonId, type HarnessKey } from "./daemonKeys.ts";
import {
	applyModels,
	modelLabel,
	modelText,
	type ObservedModel,
	sessionChanges,
} from "./harnessModel.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const H = hk("h1");

const row = (extra: Partial<ContextSizeRow> = {}): ContextSizeRow => ({
	harnessId: "h1",
	tokens: 1,
	timestampMs: 0,
	...extra,
});

/** One response to the newest request for `H`. */
const fold = (
	state: ReadonlyMap<HarnessKey, ObservedModel>,
	rows: ContextSizeRow[],
	{ seq = 1, newest = 1, tracked = new Set([H]) } = {},
) => applyModels(TEST_DAEMON, state, new Map([[H, newest]]), new Map([[H, seq]]), tracked, rows);

const opus = row({ model: "claude-opus-4-7-20250514", modelShort: "opus 4.7" });
const sonnet = row({ model: "claude-sonnet-5", modelShort: "sonnet 5" });

describe("modelLabel", () => {
	it.each([
		["no row yet", [], null],
		["a Claude id", [opus], "opus 4.7 · last turn"],
		[
			"an opencode provider/model id",
			[row({ model: "github-copilot/claude-opus-4.7", modelShort: "opus 4.7" })],
			"opus 4.7 · last turn",
		],
		[
			"an unknown id passed through",
			[row({ model: "mystery-9", modelShort: "mystery-9" })],
			"mystery-9 · last turn",
		],
	])("%s", (_name, rows, text) => {
		const label = modelLabel(fold(new Map(), rows).get(H));
		expect(label && modelText(label)).toBe(text);
	});

	it("gives the full id and says it may have changed", () => {
		expect(modelLabel(fold(new Map(), [opus]).get(H))?.title).toBe(
			"The last turn used claude-opus-4-7-20250514; the model may have changed since.",
		);
	});
});

describe("applyModels", () => {
	const seeded = fold(new Map(), [opus]);

	it("the newest turn wins on a switch", () => {
		expect(fold(seeded, [sonnet]).get(H)?.short).toBe("sonnet 5");
	});

	it("clears on a row without a model", () => {
		expect(fold(seeded, [row({ model: null, modelShort: null })]).has(H)).toBe(false);
	});

	it("clears on a row from an older daemon, which sends neither field", () => {
		expect(fold(seeded, [row()]).has(H)).toBe(false);
		const empty = new Map<HarnessKey, ObservedModel>();
		expect(fold(empty, [row()])).toBe(empty);
	});

	it("keeps the model when there is no row", () => {
		expect(fold(seeded, [])).toBe(seeded);
	});

	it("returns the same state for unchanged data", () => {
		expect(fold(seeded, [opus])).toBe(seeded);
	});

	it("ignores a stale older response", () => {
		expect(fold(seeded, [sonnet], { seq: 1, newest: 2 })).toBe(seeded);
	});

	it("ignores an untracked harness", () => {
		expect(fold(seeded, [sonnet], { tracked: new Set<HarnessKey>() })).toBe(seeded);
	});

	it("keeps the same bare id on two daemons apart", () => {
		const other = asDaemonId("d-other");
		const B1 = hk("h1", other);
		const seqs = new Map([[B1, 1]]);
		const out = applyModels(other, seeded, seqs, seqs, new Set([H, B1]), [sonnet]);
		expect(out.get(B1)?.short).toBe("sonnet 5");
		expect(out.get(H)?.short).toBe("opus 4.7");
	});
});

describe("sessionChanges", () => {
	const at = (id: string) => new Map([[H, id]]);

	it.each([
		["a new session", at("a"), at("b"), [H], [H]],
		["the first captured id", at(""), at("a"), [H], []],
		["the same id", at("a"), at("a"), [], []],
		["a harness not tracked before", new Map(), at("a"), [], []],
	])("%s", (_name, prev, next, refetch, stale) => {
		expect(sessionChanges(prev, next)).toEqual({ refetch, stale });
	});
});
