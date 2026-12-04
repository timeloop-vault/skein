import { describe, expect, it } from "vitest";
import { cacheKey, errorText, makeIdFactory, SvgCache } from "./mdMermaidUtil.ts";

describe("SvgCache", () => {
	it("drops the oldest past the cap and refreshes on set", () => {
		const c = new SvgCache(2);
		c.set("a", "1");
		c.set("b", "2");
		c.set("a", "1b");
		c.set("c", "3");
		expect(c.get("b")).toBeUndefined();
		expect(c.get("a")).toBe("1b");
		expect(c.size).toBe(2);
	});
	it("keys by theme", () => {
		expect(cacheKey(true, "x")).not.toBe(cacheKey(false, "x"));
	});
});

describe("makeIdFactory", () => {
	it("is unique and a valid identifier", () => {
		const next = makeIdFactory();
		const a = next();
		expect(a).not.toBe(next());
		expect(a).toMatch(/^[a-z][\w-]*$/i);
	});
});

describe("errorText", () => {
	it("reads Error, string, {str}, {message}", () => {
		expect(errorText(new Error(" boom "))).toBe("boom");
		expect(errorText("bad")).toBe("bad");
		expect(errorText({ str: "parse" })).toBe("parse");
		expect(errorText({ message: "m" })).toBe("m");
	});
	it("falls back and truncates", () => {
		expect(errorText(null)).toMatch(/could not/);
		expect(errorText(new Error(""))).toMatch(/could not/);
		expect(errorText("x".repeat(2000)).length).toBeLessThan(700);
	});
});
