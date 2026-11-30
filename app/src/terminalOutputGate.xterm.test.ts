import { describe, expect, it } from "vitest";
import { makeTerm } from "./emulatorGate/terminals.ts";
import { createOutputGate } from "./terminalOutputGate.ts";

describe("inOrder against a real headless xterm", () => {
	for (const hidden of [false, true]) {
		it(`parses chunks before at the old size and after at the new (hidden=${hidden})`, async () => {
			const { term } = makeTerm(80, 24);
			const gate = createOutputGate({ write: (d, cb) => term.write(d, cb) }, hidden);
			gate.write("A".repeat(30));
			gate.inOrder(() => term.resize(20, 24));
			gate.write(`\r\n${"B".repeat(30)}`);
			gate.flush();
			await new Promise<void>((res) => term.write("", res));
			expect(term.cols).toBe(20);
			// The A's were parsed at 80 cols: one row, which the resize clips to 20
			// (a parse at 20 would have wrapped them onto a second A row). The
			// B's were parsed at 20 cols, so they wrap onto two rows.
			const rows = Array.from(
				{ length: 8 },
				(_, i) => term.buffer.active.getLine(i)?.translateToString(true) ?? "",
			);
			expect(rows.filter((r) => r.startsWith("A"))).toEqual(["A".repeat(20)]);
			expect(rows.filter((r) => r.startsWith("B"))).toEqual(["B".repeat(20), "B".repeat(10)]);
		});
	}
});
