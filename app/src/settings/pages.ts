// The Settings page registry (#1036): which pages exist, their order and group.
// Pure data, no React.

export type SettingsPageId =
	| "appearance"
	| "notifications"
	| "keyboard"
	| "rooms"
	| "nudges"
	| "commandLine"
	| "thisComputer"
	| "hosts"
	| "about"
	| "agents"
	| "context"
	| "tools"
	| "review"
	| "environment"
	| "trustedFolders"
	| "status";

export type SettingsGroup = "app" | "daemon";

export interface SettingsPageDef {
	id: SettingsPageId;
	label: string;
	group: SettingsGroup;
}

export const SETTINGS_GROUP_LABEL: Record<SettingsGroup, string> = {
	app: "This app",
	daemon: "Daemon",
};

/** The muted line under each group heading in the section list. */
export const SETTINGS_GROUP_HINT: Record<SettingsGroup, string> = {
	app: "Stored on this computer",
	daemon: "Stored on the selected daemon",
};

export const SETTINGS_PAGES: readonly SettingsPageDef[] = [
	{ id: "appearance", label: "Appearance", group: "app" },
	{ id: "notifications", label: "Notifications", group: "app" },
	{ id: "keyboard", label: "Keyboard", group: "app" },
	{ id: "rooms", label: "Rooms", group: "app" },
	{ id: "nudges", label: "Prompt library", group: "app" },
	{ id: "commandLine", label: "Command line", group: "app" },
	{ id: "thisComputer", label: "This computer", group: "app" },
	{ id: "hosts", label: "Hosts", group: "app" },
	{ id: "about", label: "About", group: "app" },
	{ id: "agents", label: "Agents", group: "daemon" },
	{ id: "context", label: "Context", group: "daemon" },
	{ id: "tools", label: "Tools", group: "daemon" },
	{ id: "review", label: "Review", group: "daemon" },
	{ id: "environment", label: "Environment", group: "daemon" },
	{ id: "trustedFolders", label: "Trusted folders", group: "daemon" },
	{ id: "status", label: "Status", group: "daemon" },
];

export function pagesInGroup(group: SettingsGroup): readonly SettingsPageDef[] {
	return SETTINGS_PAGES.filter((p) => p.group === group);
}

/** True for the pages that read or write a daemon's settings. */
export function pageNeedsDaemon(id: SettingsPageId): boolean {
	return SETTINGS_PAGES.some((p) => p.id === id && p.group === "daemon");
}

export function isSettingsPageId(x: unknown): x is SettingsPageId {
	return typeof x === "string" && SETTINGS_PAGES.some((p) => p.id === x);
}
