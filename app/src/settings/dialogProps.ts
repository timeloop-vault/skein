// The props of the Settings dialog (#1036); `initialPage` picks the page it
// opens on.

import type { VersionNoticeMode } from "../claudeVersion.ts";
import type { DefaultAgents } from "../prefs.ts";
import type { Density, HarnessKind, Room, SpawnSettings, Theme } from "../types.ts";
import type { SettingsPageId } from "./pages.ts";

export interface SettingsDialogProps {
	/** Every daemon's rooms, open and archived (the Review page's projects). */
	rooms: readonly Room[];
	theme: Theme;
	density: Density;
	fontSize: number;
	fontMin: number;
	fontMax: number;
	// #17: chrome font size, a separate lever from the terminal font.
	chromeFontSize: number;
	chromeFontMin: number;
	chromeFontMax: number;
	onTheme: (v: Theme) => void;
	onDensity: (v: Density) => void;
	onFontSize: (v: number) => void;
	onChromeFontSize: (v: number) => void;
	// #158: copy a mouse selection to the clipboard as soon as it is made.
	copyOnSelect: boolean;
	onCopyOnSelect: (v: boolean) => void;
	// Notification toggles (#12 L5e), each one surface.
	notifyBadge: boolean;
	notifyToast: boolean;
	notifyUrgent: boolean;
	notifyOs: boolean;
	onNotifyBadge: (v: boolean) => void;
	onNotifyToast: (v: boolean) => void;
	onNotifyUrgent: (v: boolean) => void;
	onNotifyOs: (v: boolean) => void;
	// The local daemon's settings (#72, #3, #1); `null` while the first load is in flight.
	spawnSettings: SpawnSettings | null;
	spawnDegraded: string | null;
	spawnSettingsPath: string;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
	// #248: default agent per kind.
	defaultAgents: DefaultAgents;
	onDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
	// #491: Claude Code update notice mode.
	versionNoticeMode: VersionNoticeMode;
	onVersionNoticeMode: (mode: VersionNoticeMode) => void;
	/** The folder the agent lists are asked about: the active room's. */
	agentCwd: string;
	// #227: the app-wide worktree branch template.
	branchTemplate: string;
	onBranchTemplate: (v: string) => void;
	// #559: OS-wide shortcut that raises the Control Center.
	globalCcShortcut: boolean;
	onGlobalCcShortcut: (v: boolean) => void;
	globalCcShortcutFailed: boolean;
	// #800: also stop the daemon when quitting.
	stopDaemonOnQuit: boolean;
	onStopDaemonOnQuit: (v: boolean) => void;
	onClose: () => void;
	/** The page to open on; absent = Appearance. */
	initialPage?: SettingsPageId | undefined;
	/** A new `seq` switches the open dialog to `page` (#1041). */
	pageRequest?: PageRequest | undefined;
	/** Called with the page shown, at open and on every change (#1041). */
	onPageChange?: ((id: SettingsPageId) => void) | undefined;
}

export interface PageRequest {
	page: SettingsPageId;
	seq: number;
}
