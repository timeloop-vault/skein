import { describe, expect, it } from "vitest";
import { mountKeyFor } from "./harnessMounts.ts";
import type { Harness, LaunchMode } from "./types.ts";

type Rec = Pick<Harness, "id" | "restartGen" | "launch">;
const shell = (argv: string[]): LaunchMode => ({ mode: "shell", argv });

describe("mountKeyFor (#759)", () => {
	it("depends on restartGen", () => {
		const a: Rec = { id: "h1", restartGen: 0 };
		expect(mountKeyFor({ id: "h1", restartGen: 1 })).not.toBe(mountKeyFor(a));
		expect(mountKeyFor({ id: "h1", restartGen: 1 })).toBe(mountKeyFor({ id: "h1", restartGen: 1 }));
	});

	it("treats an absent restartGen as 0 and differs per harness", () => {
		expect(mountKeyFor({ id: "h1" })).toBe(mountKeyFor({ id: "h1", restartGen: 0 }));
		expect(mountKeyFor({ id: "h2" })).not.toBe(mountKeyFor({ id: "h1" }));
	});

	it("depends on the launch mode and the shell's argv", () => {
		const tool = mountKeyFor({ id: "h1" });
		expect(mountKeyFor({ id: "h1", launch: { mode: "tool" } })).toBe(tool);
		expect(mountKeyFor({ id: "h1", launch: shell(["bash"]) })).not.toBe(tool);
		expect(mountKeyFor({ id: "h1", launch: shell(["zsh"]) })).not.toBe(
			mountKeyFor({ id: "h1", launch: shell(["bash"]) }),
		);
	});

	it("does not depend on the stored cmd (or anything else on the record)", () => {
		const base = { id: "h1", restartGen: 2 };
		const withCmd = { ...base, cmd: ["claude", "--resume", "x"], sessionId: "x" };
		const other = { ...base, cmd: ["claude", "--session-id", "y"], sessionId: "y" };
		expect(mountKeyFor(withCmd)).toBe(mountKeyFor(other));
		expect(mountKeyFor(withCmd)).toBe(mountKeyFor(base));
	});

	it("tool -> shell -> restart: every step is a distinct key", () => {
		const keys = [
			mountKeyFor({ id: "h1" }),
			mountKeyFor({ id: "h1", launch: shell(["sh"]) }),
			mountKeyFor({ id: "h1", restartGen: 1 }),
		];
		expect(new Set(keys).size).toBe(3);
	});
});
