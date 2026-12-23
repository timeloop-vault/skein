// The command-palette item array, extracted out of App.tsx (#19) —
// pure move, no behaviour change. Built fresh every render from
// current state — cheap at prototype scale (a few dozen rows). App.tsx
// still calls this as a plain (non-memoized) function each render,
// same as before the move: the cost of one filter+map per Ctrl+K open
// is invisible, and memoizing would mean tracking every callback as a
// dep.

import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import type { PaletteItem } from "./CommandPalette.tsx";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { harnessActivity } from "./harnessActivity.ts";
import { harnessInput } from "./harnessInput.ts";
import { canReattachTelemetry } from "./harnessLaunch.ts";
import { canRestart } from "./harnessRestart.ts";
import { mailHold } from "./mailHold.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import { SETTINGS_PAGES, type SettingsPageId } from "./settings/pages.ts";
import { noSettingsPageHidden, settingsPaletteItems } from "./settings/settingsPaletteItems.ts";
import { hints } from "./shortcuts.ts";
import { canRedraw, redrawTerminal } from "./terminalRedraw.ts";
import type { Harness, Room, Theme } from "./types.ts";

export interface BuildPaletteItemsParams {
	activeRooms: Room[];
	archivedRooms: Room[];
	room: Room | undefined;
	activeHarness: Harness | undefined;
	activeRoomId: ActiveRoomKey;
	/** #449: the active room is hidden, so no items that act on it. */
	viewingPending: boolean;
	theme: Theme;
	// #560/#561: user-intent selection, so it also dismisses the temp views.
	switchRoom: (key: RoomKey) => void;
	selectHarness: (room: RoomKey, harness: HarnessKey) => void;
	setTheme: Dispatch<SetStateAction<Theme>>;
	setShowReopen: Dispatch<SetStateAction<boolean>>;
	openNewRoom: () => Promise<void>;
	toggleFilesRef: MutableRefObject<() => void>;
	toggleReviewRef: MutableRefObject<() => void>;
	toggleControlCenter: () => void;
	addHarness: (room: RoomKey) => void;
	startRenameRoom: (key: RoomKey, host?: "group" | "tab") => void;
	closeRoom: (key: RoomKey) => Promise<void>;
	// #307: the same path as the harness tab ×.
	closeHarness: (room: RoomKey, harness: HarnessKey) => void;
	cycleAlertedRoom: (delta: number) => void;
	cycleAlertedHarness: (delta: number) => void;
	// #410: "Reattach telemetry" — only offered when `activeHarness`
	// passes `hasClaudeTranscriptTail` below.
	onReattachTelemetry: (room: RoomKey, harness: HarnessKey) => void;
	// #490: fire-and-forget; the handler owns surfacing a refusal.
	onRestartHarness: (room: RoomKey, harness: HarnessKey) => void;
	// #938: switch a claude harness between the terminal and the structured view.
	onSetFrontEnd: (room: RoomKey, harness: HarnessKey, frontEnd: "pty" | "structured") => void;
	// #615: global env profile quick switch; no items when no profiles.
	envProfiles: { names: string[]; active: string | null };
	onSwitchEnvProfile: (name: string | null) => void;
	// #1041: "Settings: <page>" items.
	openSettingsPage: (id: SettingsPageId) => void;
}

export function buildPaletteItems(params: BuildPaletteItemsParams): PaletteItem[] {
	const {
		activeRooms,
		archivedRooms,
		room,
		activeHarness,
		activeRoomId,
		theme,
		switchRoom,
		selectHarness,
		setTheme,
		setShowReopen,
		openNewRoom,
		toggleFilesRef,
		toggleReviewRef,
		toggleControlCenter,
		addHarness,
		startRenameRoom,
		closeRoom,
		closeHarness,
		cycleAlertedRoom,
		cycleAlertedHarness,
		onReattachTelemetry,
		onRestartHarness,
		onSetFrontEnd,
		envProfiles,
		onSwitchEnvProfile,
	} = params;

	const paletteItems: PaletteItem[] = [];
	for (const r of activeRooms) {
		paletteItems.push({
			id: `room:${r.key}`,
			label: `${r.name}`,
			hint: `room · ${r.branch}`,
			invoke: () => switchRoom(r.key),
		});
	}
	for (const r of activeRooms) {
		for (const h of r.harnesses) {
			paletteItems.push({
				id: `harness:${h.key}`,
				label: `${HARNESS_KINDS[h.kind].name} · ${h.name}`,
				hint: `harness in ${r.name}`,
				invoke: () => {
					switchRoom(r.key);
					selectHarness(r.key, h.key);
				},
			});
		}
	}
	paletteItems.push({
		id: "cmd:new-room",
		label: "New room",
		hint: hints.newRoom,
		invoke: () => void openNewRoom(),
	});
	paletteItems.push({
		id: "cmd:control-center",
		label: "Control Center",
		hint: hints.controlCenter,
		invoke: toggleControlCenter,
	});
	paletteItems.push(
		...settingsPaletteItems(SETTINGS_PAGES, noSettingsPageHidden, params.openSettingsPage),
	);
	if (room?.cwd && !params.viewingPending) {
		paletteItems.push({
			id: "cmd:browse-files",
			label: "Files harness",
			hint: hints.files,
			invoke: () => toggleFilesRef.current(),
		});
		paletteItems.push({
			id: "cmd:review",
			label: "Review this branch",
			hint: hints.review,
			invoke: () => toggleReviewRef.current(),
		});
	}
	// #417: retired rooms are hidden from Reopen unless "Show retired".
	const reopenable = archivedRooms.filter((r) => r.retired === undefined).length;
	if (reopenable > 0) {
		paletteItems.push({
			id: "cmd:reopen-room",
			label: `Reopen room… (${reopenable})`,
			invoke: () => setShowReopen(true),
		});
	}
	if (activeRoomId && !params.viewingPending) {
		paletteItems.push({
			id: "cmd:add-harness",
			label: "Add harness to active room",
			hint: hints.addHarness,
			invoke: () => addHarness(activeRoomId),
		});
		// #241: no shortcut (out of scope) — palette-only, like reopen-room.
		// Acts on the active room's own tab (`"tab"` host) — if that room is
		// a group's open main room, it's the second-row lead tab, never the
		// top-row GroupTab (see RenameTarget in RoomStrip.tsx).
		paletteItems.push({
			id: "cmd:rename-room",
			label: "Rename room",
			invoke: () => {
				if (room) startRenameRoom(room.key, "tab");
			},
		});
		paletteItems.push({
			id: "cmd:close-room",
			label: "Close active room",
			hint: hints.closeRoom,
			invoke: () => closeRoom(activeRoomId),
		});
		if (activeHarness) {
			paletteItems.push({
				id: "cmd:close-harness",
				label: `Close active harness — ${HARNESS_KINDS[activeHarness.kind].name} · ${activeHarness.name}`,
				hint: hints.closeHarness,
				invoke: () => closeHarness(activeRoomId, activeHarness.key),
			});
		}
		// #410: only for the active room's active harness, and only when
		// it's a harness `attachClaudeEvents` would ever attach to.
		// #490: the active harness only, like reattach below. The gate is
		// computed now; a refusal rides in the hint, and invoke still goes
		// through `onRestartHarness`, which refuses safely and says why.
		if (activeHarness) {
			const caps = HARNESS_KINDS[activeHarness.kind].capabilities;
			if (caps.pty && caps.resume) {
				const gate = canRestart({
					kind: activeHarness.kind,
					capabilities: caps,
					phase: harnessActivity.get(activeHarness.key)?.phase ?? null,
					mailHeld: mailHold.get(activeHarness.key).held,
					draft: harnessInput.draft(activeHarness.key),
				});
				const entry: PaletteItem = {
					id: "cmd:restart-harness",
					label: `Restart harness: ${activeHarness.name}`,
					invoke: () => onRestartHarness(activeRoomId, activeHarness.key),
				};
				if (!gate.ok) entry.hint = `unavailable — ${gate.reason}`;
				paletteItems.push(entry);
			}
		}
		if (activeHarness?.kind === "claude") {
			const structured = activeHarness.frontEnd === "structured";
			paletteItems.push({
				id: structured ? "cmd:open-in-terminal" : "cmd:open-in-structured",
				label:
					(structured ? "Open in terminal" : "Open in structured view (experimental)") +
					// No confirm UI here: say it in the label, as the header's warning does.
					(["running", "permission"].includes(harnessActivity.get(activeHarness.key)?.phase ?? "")
						? " — interrupts the running turn"
						: ""),
				invoke: () =>
					onSetFrontEnd(activeRoomId, activeHarness.key, structured ? "pty" : "structured"),
			});
		}
		// #808: no shortcut, palette-only.
		if (activeHarness && canRedraw(activeHarness.key)) {
			const key = activeHarness.key;
			paletteItems.push({
				id: "cmd:redraw-terminal",
				label: "Redraw terminal",
				invoke: () => void redrawTerminal(key),
			});
		}
		if (activeHarness && canReattachTelemetry(activeHarness)) {
			paletteItems.push({
				id: "cmd:reattach-telemetry",
				label: `Reattach telemetry · ${activeHarness.name}`,
				invoke: () => onReattachTelemetry(activeRoomId, activeHarness.key),
			});
		}
	}
	paletteItems.push({
		id: "cmd:toggle-theme",
		label: `Toggle theme (currently ${theme})`,
		invoke: () => setTheme(theme === "dark" ? "light" : "dark"),
	});
	paletteItems.push({
		id: "cmd:reload-window",
		label: "Reload window",
		hint: hints.reload,
		invoke: () => window.location.reload(),
	});
	// #615: one entry per profile (+ none); the current one says so in its hint.
	if (envProfiles.names.length > 0) {
		const choices: (string | null)[] = [null, ...envProfiles.names];
		for (const choice of choices) {
			paletteItems.push({
				id: `cmd:env-profile:${choice ?? "none"}`,
				label: choice === null ? "Env profile: none" : `Env profile: use "${choice}"`,
				hint:
					envProfiles.active === choice
						? "active · applies on next harness start"
						: "applies on next harness start",
				invoke: () => onSwitchEnvProfile(choice),
			});
		}
	}
	// #67: inbox navigation — only surfaced when something is actually
	// pending, so Cmd+K stays uncluttered otherwise.
	const otherAlertedRooms = activeRooms.filter(
		(r) =>
			r.key !== activeRoomId &&
			r.harnesses.reduce((a, h) => a + (h.pendingNotifications ?? 0), 0) > 0,
	);
	if (otherAlertedRooms.length > 0) {
		paletteItems.push({
			id: "cmd:next-alerted-room",
			label: `Jump to next alerted room (${otherAlertedRooms.length})`,
			hint: hints.nextAlertedRoom,
			invoke: () => cycleAlertedRoom(1),
		});
		paletteItems.push({
			id: "cmd:prev-alerted-room",
			label: `Jump to previous alerted room (${otherAlertedRooms.length})`,
			hint: hints.prevAlertedRoom,
			invoke: () => cycleAlertedRoom(-1),
		});
	}
	const alertedHarnessCount = activeRooms.reduce(
		(a, r) => a + r.harnesses.filter((h) => (h.pendingNotifications ?? 0) > 0).length,
		0,
	);
	if (alertedHarnessCount > 0) {
		paletteItems.push({
			id: "cmd:next-alerted-harness",
			label: `Jump to next alerted harness (${alertedHarnessCount})`,
			hint: hints.nextAlertedHarness,
			invoke: () => cycleAlertedHarness(1),
		});
		paletteItems.push({
			id: "cmd:prev-alerted-harness",
			label: `Jump to previous alerted harness (${alertedHarnessCount})`,
			hint: hints.prevAlertedHarness,
			invoke: () => cycleAlertedHarness(-1),
		});
	}

	return paletteItems;
}
