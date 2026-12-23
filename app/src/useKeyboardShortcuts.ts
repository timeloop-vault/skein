// Window-level keyboard shortcuts, extracted out of App.tsx (#19) —
// pure move, no behaviour change. Uses isAppShortcut as the gate — that
// same predicate also makes LiveTerminal's xterm custom handler return
// false for these combos, so the byte never reaches the PTY.
// preventDefault stops the WebView's defaults (Mod+W close, Mod+= zoom,
// Mod+1..9 tab jump, etc). Mod = ⌘ on macOS, Ctrl elsewhere.
//
// Every input here is a ref (a per-render handler mirror App.tsx
// stages so this listener can stay bound across renders without
// re-listing every callback as a dep) or a stable setState setter /
// useCallback. App.tsx calls this hook at the point the effect used to
// be declared; the ref declarations + `.current =` mirrors themselves
// stay in App.tsx, since they close over values defined there.

import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { useEffect } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { shortcutBlocked } from "./pendingRooms/pendingShortcuts.ts";
import { cycleTarget, requestedActive } from "./requestedActiveHarness.ts";
import { type LastUsedByGroup, type StripSegment, topLevelTarget } from "./roomGroups.ts";
import { type ActiveRoomKey, activeHarnessKeyOf } from "./roomKeys.ts";
import { matchShortcut } from "./shortcuts.ts";
import type { Room } from "./types.ts";
import { FONT_MAX, FONT_MIN } from "./useAppSettings.ts";

export function useKeyboardShortcuts(
	visibleOrderRef: MutableRefObject<Room[]>,
	stripSegmentsRef: MutableRefObject<StripSegment[]>,
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>,
	activeRoomsRef: MutableRefObject<Room[]>,
	selectHarnessRef: MutableRefObject<(room: RoomKey, harness: HarnessKey) => void>,
	addHarnessRef: MutableRefObject<(room: RoomKey) => void>,
	closeRoomRef: MutableRefObject<(key: RoomKey) => Promise<void>>,
	cycleAlertedRoomRef: MutableRefObject<(delta: number) => void>,
	cycleAlertedHarnessRef: MutableRefObject<(delta: number) => void>,
	toggleFilesRef: MutableRefObject<() => void>,
	toggleReviewRef: MutableRefObject<() => void>,
	toggleControlCenterRef: MutableRefObject<() => void>,
	lastUsedByGroupRef: MutableRefObject<LastUsedByGroup>,
	switchRoomRef: MutableRefObject<(key: RoomKey) => void>,
	setShowPalette: Dispatch<SetStateAction<boolean>>,
	setShowSettings: Dispatch<SetStateAction<boolean>>,
	setFontSize: Dispatch<SetStateAction<number>>,
	openNewRoom: () => Promise<void>,
	addTodoForActiveRef: MutableRefObject<(scope: "room" | "global") => void>,
	closeHarnessRef: MutableRefObject<(room: RoomKey, harness: HarnessKey) => void>,
	viewingPendingRef: MutableRefObject<boolean>,
) {
	// biome-ignore lint/correctness/useExhaustiveDependencies: activeRoomIdRef/setActiveRoomId come from useRoomsStore (#19) — a ref/a setState setter, stable across renders, but biome can't prove that through a destructured custom-hook return.
	useEffect(() => {
		const cycleRoom = (delta: number) => {
			// #76: walk every room in strip order (allRoomOrder), stepping
			// into and out of groups, not the flat active-room array.
			const list = visibleOrderRef.current;
			if (list.length === 0) return;
			const active = activeRoomIdRef.current;
			const idx = list.findIndex((r) => r.key === active);
			if (idx === -1) {
				const first = list[0];
				if (first) switchRoomRef.current(first.key);
				return;
			}
			const nextIdx = (idx + delta + list.length) % list.length;
			const next = list[nextIdx];
			if (next) switchRoomRef.current(next.key);
		};

		const cycleHarness = (delta: number) => {
			const list = activeRoomsRef.current;
			const active = activeRoomIdRef.current;
			const room = list.find((r) => r.key === active);
			if (!room) return;
			// From the harness last asked for, so two quick presses advance twice
			// although the state follows the daemon's event a beat later.
			const next = cycleTarget(requestedActive, room, delta, Date.now());
			if (next) selectHarnessRef.current(room.key, next);
		};

		const onKey = (e: KeyboardEvent) => {
			// #185: the CodeMirror editor claims chords like Mod+Arrow
			// (line start/end) with preventDefault; a claimed key must
			// not ALSO drive app navigation. xterm never preventDefaults
			// app shortcuts (the isAppShortcut gate returns them to us),
			// so terminal-originated chords still arrive here unclaimed.
			if (e.defaultPrevented) return;
			const match = matchShortcut(e);
			if (!match) return;
			e.preventDefault();
			// #449: claimed, but nothing may act on a room the user cannot see.
			if (shortcutBlocked(match.action, viewingPendingRef.current)) return;

			const active = activeRoomIdRef.current;
			switch (match.action) {
				case "newRoom":
					void openNewRoom();
					break;
				case "closeRoom":
					if (active) closeRoomRef.current(active);
					break;
				case "closeHarness": {
					// #307: the same path as the tab ×, so the confirm prompt
					// and the filesRegistry dirty-buffer check apply.
					const room = activeRoomsRef.current.find((r) => r.key === active);
					const shown = room ? activeHarnessKeyOf(room) : null;
					if (room && shown) closeHarnessRef.current(room.key, shown);
					break;
				}
				case "palette":
					setShowPalette(true);
					break;
				case "files":
					// #49 phase A: jump to (or create) the room's Files
					// harness, or bounce back to the last terminal.
					toggleFilesRef.current();
					break;
				case "review":
					// #212: flip the active room's right pane to Review, and
					// back again — the same there-and-back shape as Mod+E,
					// so the chord is a toggle rather than a one-way door.
					toggleReviewRef.current();
					break;
				case "controlCenter":
					toggleControlCenterRef.current(); // #492
					break;
				case "addRoomTodo":
					addTodoForActiveRef.current("room"); // #335
					break;
				case "addGlobalTodo":
					addTodoForActiveRef.current("global"); // #335
					break;
				case "settings":
					setShowSettings(true);
					break;
				case "addHarness":
					if (active) addHarnessRef.current(active);
					break;
				case "reloadWindow":
					// #121: recover from a wedged webview (and the #120 black
					// screen on older builds). Rust-side PTYs survive the
					// reload; boot re-hydrates and resumes.
					window.location.reload();
					break;
				case "nextRoom":
					cycleRoom(1);
					break;
				case "prevRoom":
					cycleRoom(-1);
					break;
				case "nextHarness":
					cycleHarness(1);
					break;
				case "prevHarness":
					cycleHarness(-1);
					break;
				case "nextAlertedRoom":
					cycleAlertedRoomRef.current(1); // #67
					break;
				case "prevAlertedRoom":
					cycleAlertedRoomRef.current(-1); // #67
					break;
				case "nextAlertedHarness":
					cycleAlertedHarnessRef.current(1); // #67
					break;
				case "prevAlertedHarness":
					cycleAlertedHarnessRef.current(-1); // #67
					break;
				case "fontInc":
					setFontSize((s) => Math.min(FONT_MAX, s + 1));
					break;
				case "fontDec":
					setFontSize((s) => Math.max(FONT_MIN, s - 1));
					break;
				case "jumpRoom": {
					// #76: Alt+1..9 indexes the strip's TOP-LEVEL segments — one
					// slot per repository, not per room — landing on the same
					// room a click on that tab would (`topLevelTarget`).
					const seg = stripSegmentsRef.current[match.roomIndex ?? 0];
					if (seg) {
						const target = topLevelTarget(seg, lastUsedByGroupRef.current, activeRoomsRef.current);
						if (target) switchRoomRef.current(target.key);
					}
					break;
				}
			}
		};

		window.addEventListener("keydown", onKey);
		return () => window.removeEventListener("keydown", onKey);
		// `openNewRoom` is a stable useCallback([]) — listed to satisfy
		// exhaustive-deps, and it never causes a re-subscribe.
	}, [setFontSize, openNewRoom]);
}
