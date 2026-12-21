import { afterEach, describe, expect, it, vi } from "vitest";

// shortcuts.ts reads `navigator.platform` at import time, so each platform
// gets a fresh module instance under a stubbed navigator. That makes the
// suite independent of the OS it runs on.
const PLATFORMS = [
	{
		name: "mac",
		platform: "MacIntel",
		isMac: true,
		mod: { metaKey: true },
		wrongMod: { altKey: true },
		label: "⌘",
	},
	{
		name: "windows",
		platform: "Win32",
		isMac: false,
		mod: { altKey: true },
		wrongMod: { metaKey: true },
		label: "Alt",
	},
	{
		name: "linux",
		platform: "Linux x86_64",
		isMac: false,
		mod: { altKey: true },
		wrongMod: { metaKey: true },
		label: "Alt",
	},
] as const;

const load = async (platform: string) => {
	vi.stubGlobal("navigator", { platform });
	vi.resetModules();
	return import("./shortcuts.ts");
};

const ev = (code: string, init: Partial<KeyboardEvent> = {}) =>
	({
		code,
		altKey: false,
		metaKey: false,
		shiftKey: false,
		ctrlKey: false,
		...init,
	}) as KeyboardEvent;

afterEach(() => {
	vi.unstubAllGlobals();
});

describe.each(PLATFORMS)("shortcuts on $name", (p) => {
	it("detects the platform from the stub", async () => {
		const m = await load(p.platform);
		expect(m.isMac).toBe(p.isMac);
		expect(m.modLabel).toBe(p.label);
	});

	describe("todo shortcuts (#335)", () => {
		it("Mod+T adds a room todo, Mod+Shift+T a global one", async () => {
			const { matchShortcut } = await load(p.platform);
			expect(matchShortcut(ev("KeyT", p.mod))?.action).toBe("addRoomTodo");
			expect(matchShortcut(ev("KeyT", { ...p.mod, shiftKey: true }))?.action).toBe("addGlobalTodo");
		});
		it("a bare T, or the other platform's modifier, is not an app shortcut", async () => {
			const { matchShortcut } = await load(p.platform);
			expect(matchShortcut(ev("KeyT"))).toBeNull();
			expect(matchShortcut(ev("KeyT", p.wrongMod))).toBeNull();
		});
	});

	describe("close shortcuts (#307)", () => {
		it("Mod+W closes the room, Mod+Shift+W the active harness", async () => {
			const { matchShortcut } = await load(p.platform);
			expect(matchShortcut(ev("KeyW", p.mod))?.action).toBe("closeRoom");
			expect(matchShortcut(ev("KeyW", { ...p.mod, shiftKey: true }))?.action).toBe("closeHarness");
		});
		it("Mod+Shift+W is swallowed from the terminal as an app shortcut", async () => {
			const { isAppShortcut } = await load(p.platform);
			expect(isAppShortcut(ev("KeyW", { ...p.mod, shiftKey: true }))).toBe(true);
		});
		it("has a hint", async () => {
			const { hints } = await load(p.platform);
			expect(hints.closeHarness).toBe(`${p.label} ⇧ W`);
		});
	});
});

describe.each(PLATFORMS)("shortcutListForDisplay on $name", (p) => {
	it("lists each action's chord once and covers every action", async () => {
		const { shortcutListForDisplay } = await load(p.platform);
		const list = shortcutListForDisplay();
		const chords = list.map((i) => i.chord);
		expect(new Set(chords).size).toBe(chords.length);
		const actions = new Set(list.map((i) => i.action));
		for (const a of ["newRoom", "closeHarness", "nextRoom", "prevRoom", "jumpRoom", "fontDec"]) {
			expect(actions.has(a as never)).toBe(true);
		}
		expect(list.every((i) => i.label.length > 0)).toBe(true);
	});

	it("renders chords for the platform", async () => {
		const { shortcutListForDisplay } = await load(p.platform);
		const by = (c: string) => shortcutListForDisplay().find((i) => i.chord === c)?.action;
		expect(by(`${p.label}+⇧+W`)).toBe("closeHarness");
		expect(by(`${p.label}+1-9`)).toBe("jumpRoom");
		expect(by(p.isMac ? "⌘+⇧+→" : "Alt+Ctrl+→")).toBe("nextRoom");
		expect(by(`${p.label}+Tab`)).toBe(p.isMac ? "nextRoom" : undefined);
	});

	it("has one entry per binding plus the room-jump row, and unique (action, chord) pairs", async () => {
		const { shortcutListForDisplay, BINDINGS } = await load(p.platform);
		const list = shortcutListForDisplay();
		expect(list.length).toBe(BINDINGS.length + 1);
		const pairs = list.map((i) => `${i.action}:${i.chord}`);
		expect(new Set(pairs).size).toBe(pairs.length);
	});
});
