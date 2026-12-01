import { describe, expect, it } from "vitest";
import { globMatch, ruleError, toRule } from "./contextLimits.ts";

describe("globMatch", () => {
	it("matches literals exactly and case-sensitively", () => {
		expect(globMatch("build", "build")).toBe(true);
		expect(globMatch("build", "Build")).toBe(false);
		expect(globMatch("build", "builder")).toBe(false);
	});
	it("star matches any run, including empty", () => {
		expect(globMatch("*", "anything")).toBe(true);
		expect(globMatch("code-*", "code-review")).toBe(true);
		expect(globMatch("code-*", "code-")).toBe(true);
		expect(globMatch("*-review", "code-review")).toBe(true);
		expect(globMatch("a*b*c", "aXXbYYc")).toBe(true);
		expect(globMatch("a*b*c", "aXXbYY")).toBe(false);
	});
	it("question mark matches exactly one char", () => {
		expect(globMatch("a?c", "abc")).toBe(true);
		expect(globMatch("a?c", "ac")).toBe(false);
		expect(globMatch("a?c", "abbc")).toBe(false);
	});
	it("a blank pattern never matches", () => {
		expect(globMatch("", "")).toBe(false);
		expect(globMatch("", "x")).toBe(false);
	});
});

describe("ruleError", () => {
	it("accepts a pattern and a positive integer", () => {
		expect(ruleError({ pattern: "a*", limit: 1000 })).toBeNull();
	});
	it("rejects a blank pattern", () => {
		expect(ruleError({ pattern: "  ", limit: 1000 })).not.toBeNull();
	});
	it("rejects a missing, invalid or non-positive limit", () => {
		expect(ruleError({ pattern: "a", limit: null })).not.toBeNull();
		expect(ruleError({ pattern: "a", limit: "invalid" })).not.toBeNull();
		expect(ruleError({ pattern: "a", limit: 0 })).not.toBeNull();
		expect(ruleError({ pattern: "a", limit: -5 })).not.toBeNull();
		expect(ruleError({ pattern: "a", limit: 1.5 })).not.toBeNull();
	});
});

describe("toRule", () => {
	it("trims the pattern and omits a blank body", () => {
		expect(toRule(" a* ", 10, "  ")).toEqual({ pattern: "a*", limit: 10 });
		expect("body" in toRule("a", 10, "")).toBe(false);
	});
	it("keeps a non-blank body as typed", () => {
		expect(toRule("a", 10, "stop {agent}")).toEqual({
			pattern: "a",
			limit: 10,
			body: "stop {agent}",
		});
	});
});
