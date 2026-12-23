import { describe, expect, it } from "vitest";
import type { ShortcutAction } from "../shortcuts.ts";
import { shortcutBlocked } from "./pendingShortcuts.ts";

describe("shortcutBlocked", () => {
	const onActive: ShortcutAction[] = [
		"closeRoom",
		"closeHarness",
		"addHarness",
		"files",
		"review",
		"nextHarness",
		"prevHarness",
		"addRoomTodo",
		"addGlobalTodo",
	];
	const appLevel: ShortcutAction[] = [
		"newRoom",
		"palette",
		"settings",
		"controlCenter",
		"nextRoom",
		"prevRoom",
		"jumpRoom",
		"nextAlertedRoom",
		"nextAlertedHarness",
		"reloadWindow",
		"fontInc",
	];

	it("blocks active-room actions only while a placeholder is viewed", () => {
		for (const action of onActive) {
			expect(shortcutBlocked(action, true)).toBe(true);
			expect(shortcutBlocked(action, false)).toBe(false);
		}
	});

	it("leaves app-level actions and room navigation alone", () => {
		for (const action of appLevel) expect(shortcutBlocked(action, true)).toBe(false);
	});
});
