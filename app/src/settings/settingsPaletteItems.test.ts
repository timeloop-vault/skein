import { describe, expect, it, vi } from "vitest";
import { SETTINGS_PAGES, type SettingsPageId } from "./pages.ts";
import { noSettingsPageHidden, settingsPaletteItems } from "./settingsPaletteItems.ts";

describe("settingsPaletteItems", () => {
	it("makes one item per page, in registry order", () => {
		const items = settingsPaletteItems(SETTINGS_PAGES, noSettingsPageHidden, () => {});
		expect(items.map((i) => i.id)).toEqual(SETTINGS_PAGES.map((p) => `cmd:settings:${p.id}`));
		expect(items.map((i) => i.label)).toEqual(SETTINGS_PAGES.map((p) => `Settings: ${p.label}`));
		expect(items[0]?.label).toBe("Settings: Appearance");
	});

	it("skips a page the predicate hides", () => {
		const items = settingsPaletteItems(
			SETTINGS_PAGES,
			(id) => id === "hosts",
			() => {},
		);
		expect(items).toHaveLength(SETTINGS_PAGES.length - 1);
		expect(items.some((i) => i.id === "cmd:settings:hosts")).toBe(false);
	});

	it("opens the page on invoke", () => {
		const open = vi.fn<(id: SettingsPageId) => void>();
		const items = settingsPaletteItems(SETTINGS_PAGES, noSettingsPageHidden, open);
		items.find((i) => i.id === "cmd:settings:agents")?.invoke();
		expect(open).toHaveBeenCalledExactlyOnceWith("agents");
	});
});
