import { describe, expect, it } from "vitest";
import { initialSettingsPage } from "./initialPage.ts";
import {
	isSettingsPageId,
	pageNeedsDaemon,
	pagesInGroup,
	SETTINGS_GROUP_HINT,
	SETTINGS_GROUP_LABEL,
	SETTINGS_PAGES,
	type SettingsPageId,
} from "./pages.ts";

describe("settings pages", () => {
	it("lists the app group then the daemon group, in order", () => {
		expect(pagesInGroup("app").map((p) => p.id)).toEqual([
			"appearance",
			"notifications",
			"keyboard",
			"rooms",
			"nudges",
			"commandLine",
			"thisComputer",
			"hosts",
			"about",
		]);
		expect(pagesInGroup("daemon").map((p) => p.id)).toEqual([
			"agents",
			"context",
			"tools",
			"review",
			"environment",
			"trustedFolders",
			"status",
		]);
		expect(SETTINGS_PAGES.map((p) => p.group)).toEqual([
			...pagesInGroup("app").map(() => "app"),
			...pagesInGroup("daemon").map(() => "daemon"),
		]);
	});
	it("has unique ids and group labels", () => {
		const ids = SETTINGS_PAGES.map((p) => p.id);
		expect(new Set(ids).size).toBe(ids.length);
		expect(SETTINGS_GROUP_LABEL).toEqual({ app: "This app", daemon: "Daemon" });
	});
	it("gives every group a label and a hint", () => {
		for (const group of ["app", "daemon"] as const) {
			expect(SETTINGS_GROUP_LABEL[group]).not.toBe("");
			expect(SETTINGS_GROUP_HINT[group]).not.toBe("");
		}
		expect(SETTINGS_GROUP_HINT).toEqual({
			app: "Stored on this computer",
			daemon: "Stored on the selected daemon",
		});
	});
	it("needs a daemon only for the daemon group", () => {
		for (const p of SETTINGS_PAGES) expect(pageNeedsDaemon(p.id)).toBe(p.group === "daemon");
	});
	it("validates ids", () => {
		expect(isSettingsPageId("hosts")).toBe(true);
		expect(isSettingsPageId("nope")).toBe(false);
		expect(isSettingsPageId(3)).toBe(false);
	});
});

describe("initialSettingsPage", () => {
	it("defaults to appearance", () => {
		expect(initialSettingsPage()).toBe("appearance");
		expect(initialSettingsPage("bogus" as SettingsPageId)).toBe("appearance");
	});
	it("honours a valid request", () => {
		expect(initialSettingsPage("hosts")).toBe("hosts");
	});
});
