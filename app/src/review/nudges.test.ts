import { describe, expect, it } from "vitest";
import { NUDGE_ADDRESS_COMMENTS, NUDGE_LAND, NUDGE_LAPSED, selectNudge } from "./nudges.ts";
import { type SignoffStatus, signoffState } from "./signoff.ts";

describe("selectNudge", () => {
	it("nudges to land when signed off and not stale", () => {
		expect(selectNudge("approved", 0)).toEqual({ label: "Nudge: land", body: NUDGE_LAND });
	});

	it("nudges about the lapse even with open threads", () => {
		// A lapsed sign-off is the more urgent fact — it says the agent
		// may still believe it is cleared to land.
		expect(selectNudge("stale", 3)).toEqual({ label: "Nudge: lapsed", body: NUDGE_LAPSED });
	});

	it("nudges to address comments when nothing is signed off but threads are open", () => {
		expect(selectNudge("none", 2)).toEqual({
			label: "Nudge: address comments",
			body: NUDGE_ADDRESS_COMMENTS,
		});
	});

	it("has nothing to nudge about otherwise", () => {
		expect(selectNudge("none", 0)).toBeUndefined();
	});
});

// The composition `useReviewNudge` runs.
describe("selectNudge and whether sign-off is required", () => {
	const records = {
		none: {},
		approved: { approved: true },
		stale: { stale: true },
	} satisfies Record<string, Partial<SignoffStatus>>;
	const pick = (over: Partial<SignoffStatus>, unresolved: number) =>
		selectNudge(
			signoffState({
				approved: false,
				stale: false,
				unresolvedCount: unresolved,
				unaddressedCount: 0,
				canSignOff: true,
				...over,
			}),
			unresolved,
		)?.body;

	it.each(Object.entries(records))("never lands or lapses when not required: %s", (_name, r) => {
		expect(pick({ ...r, required: false }, 0)).toBeUndefined();
		expect(pick({ ...r, required: false }, 2)).toBe(NUDGE_ADDRESS_COMMENTS);
	});

	it.each([
		["missing", {}],
		["true", { required: true }],
	] as const)("keeps the sign-off nudges when required is %s", (_name, flag) => {
		for (const unresolved of [0, 2]) {
			expect(pick({ ...records.approved, ...flag }, unresolved)).toBe(NUDGE_LAND);
			expect(pick({ ...records.stale, ...flag }, unresolved)).toBe(NUDGE_LAPSED);
		}
		expect(pick({ ...records.none, ...flag }, 0)).toBeUndefined();
		expect(pick({ ...records.none, ...flag }, 2)).toBe(NUDGE_ADDRESS_COMMENTS);
	});
});
