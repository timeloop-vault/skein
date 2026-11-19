// #808: Skein's own `skein://` links (#813) keep working when the widget's
// buffer was filled by redraw frames instead of the harness's raw output.
//
// The frames below are HAND-WRITTEN, not recorded encoder output (a new real
// fixture needs the Rust replay tooling, which only regenerates the existing
// recordings). They use only sequences seen in claude-session.frames.json:
// `ESC[?2026h` / `ESC[?2026l` (synchronized update), `ESC[0m`, `ESC[r;1H`
// (CUP), `ESC[K` (EL). The wrap shape follows redraw/rows.rs `write_row`: a
// row that continues into the next is written through the last column with
// no EL, and the next row is not positioned (no CUP), so xterm's autowrap
// sets its `isWrapped`.
//
// The link code under test is the real WebLinksAddon fed `URI_REGEX` exactly
// as terminalSetup.ts does; the headless terminal has no linkifier, so a thin
// stand-in captures the provider the addon registers and reads the headless
// buffer.

import { WebLinksAddon } from "@xterm/addon-web-links";
import type { Terminal } from "@xterm/headless";
import { describe, expect, it } from "vitest";
import { URI_REGEX } from "../terminalLinks.ts";
import { makeTerm, write } from "./terminals.ts";

interface Provider {
	provideLinks(y: number, cb: (links: { text: string }[] | undefined) => void): void;
}

/** Link texts the real provider finds on 1-based buffer row `y`. */
function linksOn(term: Terminal, y: number): string[] {
	let provider: Provider | undefined;
	const host = {
		buffer: term.buffer,
		cols: term.cols,
		rows: term.rows,
		registerLinkProvider(p: Provider) {
			provider = p;
			return { dispose() {} };
		},
	};
	const clicked: string[] = [];
	new WebLinksAddon((_e, uri) => clicked.push(uri), { urlRegex: URI_REGEX }).activate(
		host as never,
	);
	let found: string[] = [];
	provider?.provideLinks(y, (links) => {
		found = (links ?? []).map((l) => l.text);
	});
	return found;
}

const SYNC_OPEN = "\x1b[?2026h\x1b[0m";
const SYNC_CLOSE = "\x1b[?2026l";
const COLS = 16;
const LINK = "skein://room/abc123def"; // 22 chars: wider than the terminal

describe("skein:// links on a frames-fed terminal", () => {
	it("finds a link that fits on one row", async () => {
		const { term } = makeTerm(COLS, 4);
		const link = "skein://room/ab"; // 15 chars
		await write(term, `${SYNC_OPEN}\x1b[1;1H\x1b[K${link}${SYNC_CLOSE}`);
		expect(linksOn(term, 1)).toEqual([link]);
		term.dispose();
	});

	it("joins a link wrapped across two rows into the full uri", async () => {
		const { term } = makeTerm(COLS, 4);
		// Row 1 through the margin (16 cells), row 2 continues unpositioned.
		const frame = `${SYNC_OPEN}\x1b[1;1H\x1b[K${LINK.slice(0, COLS)}${LINK.slice(COLS)}\x1b[K${SYNC_CLOSE}`;
		await write(term, frame);
		expect(term.buffer.active.getLine(1)?.isWrapped).toBe(true);
		expect(linksOn(term, 1)).toEqual([LINK]);
		expect(linksOn(term, 2)).toEqual([LINK]);
		term.dispose();
	});

	it("does not join rows that are not a wrap", async () => {
		const { term } = makeTerm(COLS, 4);
		// Row 2 is positioned with CUP + EL (an ordinary row), so no wrap flag.
		const frame = `${SYNC_OPEN}\x1b[1;1H\x1b[K${LINK.slice(0, COLS)}\x1b[2;1H\x1b[K${LINK.slice(COLS)}${SYNC_CLOSE}`;
		await write(term, frame);
		expect(term.buffer.active.getLine(1)?.isWrapped).toBe(false);
		expect(linksOn(term, 1)).toEqual([LINK.slice(0, COLS)]);
		expect(linksOn(term, 2)).toEqual([]);
		term.dispose();
	});
});
