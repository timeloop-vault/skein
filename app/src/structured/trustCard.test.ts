import { describe, expect, it } from "vitest";
import {
	acceptErrorLine,
	coversSentence,
	errorCode,
	GROUP_TITLES,
	groupTitle,
	moreCount,
	trustOffer,
} from "./trustCard.ts";
import type { BringsGroup, BringsKind, FolderTrustReport, FolderTrustState } from "./types.ts";

const kinds: Record<BringsKind, true> = {
	hooks: true,
	mcpServers: true,
	helpers: true,
	env: true,
	preApproved: true,
	plugins: true,
	other: true,
};

const group = (shown: number, total: number): BringsGroup => ({
	kind: "hooks",
	total,
	items: Array.from({ length: shown }, (_, i) => ({ label: `h${i}`, source: "settings.json" })),
});

const report = (over: Partial<FolderTrustReport> = {}): FolderTrustReport => ({
	state: "untrusted",
	folder: "/work/repo",
	coversWorktrees: false,
	brings: [group(1, 1)],
	uninspected: [],
	token: "t1",
	...over,
});

const codes = [null, "changed", "not_storable", "start_failed", "something_else"];

describe("groupTitle", () => {
	it("has a title for every kind", () => {
		expect(Object.keys(GROUP_TITLES).sort()).toEqual(Object.keys(kinds).sort());
		for (const kind of Object.keys(kinds) as BringsKind[]) {
			expect(groupTitle(kind)).toBeTruthy();
		}
	});
	it("calls a kind it does not know an other setting", () => {
		expect(groupTitle("newKind" as BringsKind)).toBe(GROUP_TITLES.other);
	});
});

describe("moreCount", () => {
	it.each([
		["capped", 3, 10, 7],
		["uncapped", 3, 3, 0],
		["total below the shown items", 3, 1, 0],
		["empty", 0, 0, 0],
	])("%s", (_name, shown, total, more) => {
		expect(moreCount(group(shown, total))).toBe(more);
	});
});

describe("errorCode", () => {
	it("reads the code from an Error or a string", () => {
		expect(errorCode(new Error("changed: the folder moved"))).toBe("changed");
		expect(errorCode("not_storable: cannot store")).toBe("not_storable");
		expect(errorCode("start_failed: line one\nline two")).toBe("start_failed");
	});
	it.each([
		"no code here",
		"changed",
		"changed:no space",
		"Changed: capital",
		"start-failed: hyphen",
		"code2: digit",
		"two words: here",
		" changed: leading space",
		"_x: leading underscore",
		"Error: changed: wrapped",
		"",
	])("finds none in %j", (text) => {
		expect(errorCode(text)).toBeNull();
	});
	it.each([[null], [undefined], [42], [{}], [{ message: "changed: x" }], [["a", "b"]]])(
		"gives null for %j",
		(input) => {
			expect(errorCode(input)).toBeNull();
		},
	);
});

describe("acceptErrorLine", () => {
	it("asks for a review when the folder changed", () => {
		expect(acceptErrorLine("changed: token mismatch")).toBe(
			"The folder's settings changed since this was shown. Review the new list.",
		);
	});
	it("keeps the daemon's sentence when nothing can be stored", () => {
		expect(acceptErrorLine(new Error("not_storable: The folder has no stable path."))).toBe(
			"The folder has no stable path.",
		);
	});
	it("keeps the daemon's sentence when the start failed, with one full stop", () => {
		expect(acceptErrorLine("start_failed: adapter not found..")).toBe(
			"The folder is trusted now, but the session did not start: adapter not found. Use Restart harness to try again.",
		);
	});
	it("shows an unknown code or an uncoded message as it came", () => {
		expect(acceptErrorLine("busy: try later")).toBe("busy: try later");
		expect(acceptErrorLine(new Error("daemon connection closed"))).toBe("daemon connection closed");
	});
});

describe("coversSentence", () => {
	it("follows coversWorktrees", () => {
		expect(coversSentence(true)).toContain("every folder and worktree");
		expect(coversSentence(false)).toContain("this folder and the folders inside it");
		expect(coversSentence(false)).not.toContain("worktree");
	});
});

describe("trustOffer", () => {
	it.each([
		["untrusted", null, "ask", "Trust and start", true],
		["untrusted", "changed", "ask", "Trust and start", true],
		["untrusted", "something_else", "ask", "Trust and start", true],
		["untrusted", "not_storable", "ask", null, true],
		["untrusted", "start_failed", "ask", null, false],
		["unreadable", null, "ask", "Trust and start", true],
		["unreadable", "not_storable", "ask", null, true],
		["unreadable", "start_failed", "ask", null, false],
		["trusted", null, "trusted", "Start", false],
		["trusted", "changed", "trusted", "Start", false],
		["trusted", "start_failed", "trusted", null, false],
	] as const)("%s after %s", (state, code, view, accept, decline) => {
		expect(trustOffer(report({ state }), code)).toMatchObject({ view, accept, decline });
	});

	// `changed` itself withholds nothing: the card re-reads and the old token is
	// the daemon's to refuse. While re-reading the card renders no offer at all.
	it("offers a yes on the report re-read after `changed`", () => {
		expect(trustOffer(report({ token: "t2" }), "changed").accept).toBe("Trust and start");
	});

	it("says why Claude's record could not be read", () => {
		const offer = trustOffer(report({ state: "unreadable", reason: "bad JSON" }), null);
		expect(offer.unreadable).toBe("Claude's own record could not be read: bad JSON");
		expect(trustOffer(report({ state: "unreadable" }), null).unreadable).toBe(
			"Claude's own record could not be read: no reason given",
		);
		expect(trustOffer(report({ reason: "ignored" }), null).unreadable).toBeNull();
	});

	it("says what a yes covers only when one is offered", () => {
		for (const coversWorktrees of [true, false]) {
			expect(trustOffer(report({ coversWorktrees }), null).covers).toBe(
				coversSentence(coversWorktrees),
			);
		}
		expect(trustOffer(report(), "not_storable").covers).toBeNull();
		expect(trustOffer(report(), "start_failed").covers).toBeNull();
		expect(trustOffer(report({ state: "trusted" }), null).covers).toBeNull();
	});

	it("says nothing was found only with no groups and nothing uninspected", () => {
		const found = (over: Partial<FolderTrustReport>) => trustOffer(report(over), null).nothingFound;
		expect(found({ brings: [] })).toBe(true);
		expect(found({ brings: [], uninspected: [".mcp.json"] })).toBe(false);
		expect(found({})).toBe(false);
		expect(found({ state: "trusted", brings: [] })).toBe(false);
	});

	it("never offers a yes on an untrusted folder after `not_storable`", () => {
		const states: FolderTrustState[] = ["untrusted", "unreadable"];
		for (const state of states) {
			for (const coversWorktrees of [true, false]) {
				for (const brings of [[], [group(1, 5)]]) {
					for (const uninspected of [[], ["a"]]) {
						for (const trustedBy of ["claude", "skein", undefined] as const) {
							const input = report({
								state,
								coversWorktrees,
								brings,
								uninspected,
								...(trustedBy ? { trustedBy } : {}),
							});
							expect(trustOffer(input, "not_storable").accept).toBeNull();
						}
					}
				}
			}
		}
	});

	it("does not bring the yes back when a review follows `not_storable`", () => {
		// A review clears the last code; only the remembered refusal is left.
		for (const code of [null, "changed", "something_else"]) {
			const offer = trustOffer(report({ token: "t2" }), code, true);
			expect(offer).toMatchObject({ view: "ask", accept: null, decline: true, covers: null });
		}
	});

	it("offers only the two known labels, whatever the code", () => {
		for (const state of ["trusted", "untrusted", "unreadable"] as const) {
			for (const code of codes) {
				expect(["Trust and start", "Start", null]).toContain(
					trustOffer(report({ state }), code).accept,
				);
			}
		}
	});
});
