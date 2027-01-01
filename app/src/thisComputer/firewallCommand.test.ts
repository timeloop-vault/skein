import { describe, expect, it } from "vitest";
import { checkCommands, firewallCommand } from "./firewallCommand.ts";

describe("firewallCommand", () => {
	it("quotes the program for PowerShell", () => {
		expect(firewallCommand(7443, "C:\\Users\\O'Neil $x\\skeind.exe")).toBe(
			"New-NetFirewallRule -DisplayName \"Skein (skeind)\" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 7443 -Program 'C:\\Users\\O''Neil $x\\skeind.exe'",
		);
		expect(firewallCommand(1, "a\u2019b")).toContain("'a\u2019\u2019b'");
	});
});

describe("checkCommands", () => {
	it("leaves the address open for all addresses", () => {
		expect(checkCommands("100.64.0.5", 7443).unix).toBe("nc -vz 100.64.0.5 7443");
		expect(checkCommands("0.0.0.0", 7443).windows).toBe("Test-NetConnection <address> -Port 7443");
	});
});
