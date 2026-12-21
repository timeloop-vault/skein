import { describe, expect, it } from "vitest";
import { PAIR_COMMAND_PLACEHOLDER, pairCommand, shellQuote } from "./pairCommand.ts";

describe("pairCommand", () => {
	it("shows the placeholder for an empty or blank name", () => {
		expect(pairCommand("")).toBe(PAIR_COMMAND_PLACEHOLDER);
		expect(pairCommand("   ")).toBe(PAIR_COMMAND_PLACEHOLDER);
	});

	it("leaves a plain name bare", () => {
		expect(pairCommand("laptop-2.home_a")).toBe("skeind pair --name laptop-2.home_a");
	});

	it("single-quotes a name with spaces", () => {
		expect(pairCommand("My Laptop")).toBe("skeind pair --name 'My Laptop'");
	});

	it("writes an embedded quote as '\\''", () => {
		expect(shellQuote("it's")).toBe("'it'\\''s'");
	});

	it("quotes shell metacharacters and non-ASCII", () => {
		expect(shellQuote("a$b")).toBe("'a$b'");
		expect(shellQuote("Åsa-dator")).toBe("'Åsa-dator'");
	});

	it("trims the name first", () => {
		expect(pairCommand("  laptop ")).toBe("skeind pair --name laptop");
	});
});
