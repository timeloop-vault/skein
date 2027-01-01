import { describe, expect, it } from "vitest";
import { PAIR_COMMAND_PLACEHOLDER, pairCommand, shellQuote } from "./pairCommand.ts";

describe("pairCommand", () => {
	it("shows the placeholder for an empty or blank name", () => {
		expect(pairCommand("")).toEqual({ command: PAIR_COMMAND_PLACEHOLDER });
		expect(pairCommand("   ")).toEqual({ command: PAIR_COMMAND_PLACEHOLDER });
	});

	it("leaves a plain name bare", () => {
		expect(pairCommand("laptop-2.home_a").command).toBe("skeind pair --name laptop-2.home_a");
	});

	it("single-quotes a name with spaces", () => {
		expect(pairCommand("My Laptop").command).toBe("skeind pair --name 'My Laptop'");
	});

	it("writes an embedded quote as '\\''", () => {
		expect(shellQuote("it's")).toBe("'it'\\''s'");
	});

	it("quotes shell metacharacters and non-ASCII", () => {
		expect(shellQuote("a$b")).toBe("'a$b'");
		expect(shellQuote("Åsa-dator")).toBe("'Åsa-dator'");
	});

	it("trims the name first", () => {
		expect(pairCommand("  laptop ").command).toBe("skeind pair --name laptop");
	});
});

describe("pairCommand for Windows", () => {
	const command = (args: string) => ({ command: `skeind pair --name ${args}` });
	const powershell = (args: string) => ({ ...command(args), note: "powershell-only" });
	const unusable = { command: PAIR_COMMAND_PLACEHOLDER, note: "unusable-name" };

	it("shows the placeholder for a blank name", () => {
		expect(pairCommand("  ", "windows")).toEqual({ command: PAIR_COMMAND_PLACEHOLDER });
	});

	it("leaves a plain name bare", () => {
		expect(pairCommand("laptop-1", "windows")).toEqual(command("laptop-1"));
	});

	it("never leaves a leading dash bare", () => {
		expect(pairCommand("-my.laptop", "windows")).toEqual(command('"-my.laptop"'));
		expect(pairCommand("-my.laptop").command).toBe("skeind pair --name -my.laptop");
	});

	it("gives no command when cmd would run part of a single-quoted name", () => {
		expect(pairCommand("$ &calc& $", "windows")).toEqual(unusable);
		expect(pairCommand("100% | done", "windows")).toEqual(unusable);
		for (const op of ["<", ">", "^"]) {
			expect(pairCommand(`a \` ${op} b`, "windows")).toEqual(unusable);
		}
		expect(pairCommand("a \u201c&\u201d b", "windows")).toEqual(unusable);
		expect(pairCommand("a & b", "windows")).toEqual(command('"a & b"'));
	});

	it("double-quotes a name every shell reads the same", () => {
		expect(pairCommand("my laptop", "windows")).toEqual(command('"my laptop"'));
		expect(pairCommand("it's mine", "windows")).toEqual(command(`"it's mine"`));
		expect(pairCommand("Åsa's dator", "windows")).toEqual(command(`"Åsa's dator"`));
	});

	it("single-quotes for PowerShell when double quotes would expand", () => {
		expect(pairCommand("cost $HOME", "windows")).toEqual(powershell("'cost $HOME'"));
		expect(pairCommand("it's $5", "windows")).toEqual(powershell("'it''s $5'"));
		expect(pairCommand("50% off", "windows")).toEqual(powershell("'50% off'"));
		expect(pairCommand("a `tick", "windows")).toEqual(powershell("'a `tick'"));
	});

	it("treats curly quotes as PowerShell quotes", () => {
		expect(pairCommand("a \u201cb\u201d", "windows")).toEqual(powershell("'a \u201cb\u201d'"));
		expect(pairCommand("it\u2019s $5", "windows")).toEqual(powershell("'it\u2019\u2019s $5'"));
	});

	it("gives no command for a double quote or a trailing backslash", () => {
		expect(pairCommand('say "hi"', "windows")).toEqual(unusable);
		expect(pairCommand("name\\", "windows")).toEqual(unusable);
	});
});
