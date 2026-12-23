// L5b — window-focus state + OS-notification permission, for
// useHarnessNotifications (#459 split; no behaviour change). The
// notification logic skips firing an OS banner when Skein is the focused
// app, because the user is already looking at the badge update in real
// time and an extra OS-level banner is just noise. Refs (not state) since
// the transition callback reads these synchronously and we don't want
// them to retrigger the subscription effect on every focus change.

import {
	isPermissionGranted,
	requestPermission,
} from "@choochmeque/tauri-plugin-notifications-api";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { MutableRefObject } from "react";
import { useEffect } from "react";
import { requestedActive, shouldClearDisplayedBadge } from "./requestedActiveHarness.ts";
import { type ActiveRoomKey, activeHarnessKeyOf } from "./roomKeys.ts";
import type { Room } from "./types.ts";
import { writePending } from "./viewFieldWrites.ts";
import { createWindowFocusState } from "./windowFocusState.ts";

export type NotificationPermission = "unknown" | "granted" | "denied";

export function useWindowFocusPermission(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>,
	windowFocusedRef: MutableRefObject<boolean>,
	notificationPermissionRef: MutableRefObject<NotificationPermission>,
) {
	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef/activeRoomIdRef come from useRoomsStore (#19) — refs, stable across renders, but biome can't prove that through a destructured custom-hook return.
	useEffect(() => {
		const win = getCurrentWindow();
		let unlisten: (() => void) | null = null;
		let disposed = false;
		// Clear the badge on the currently-displayed harness. Used
		// both by the (activeRoomId, displayedHarnessId) effect
		// AND by the focus listener — coming back to Skein on the
		// same harness you alt+tabbed away from also counts as
		// "viewing it now," but that effect doesn't re-fire because
		// neither tuple value changed. Hook the focus→true edge
		// instead.
		const clearDisplayedHarnessPending = () => {
			const room = roomsRef.current.find((r) => r.key === activeRoomIdRef.current);
			if (!room) return;
			const displayedH = activeHarnessKeyOf(room);
			if (!displayedH) return;
			// Same rule as the on-view effect: mid-jump the displayed harness is unseen.
			const req = requestedActive.pending(room, Date.now());
			// A skip here needs no re-check of its own: the on-view effect in
			// useHarnessNotifications re-checks at the pending entry's expiry (it
			// runs for the same room and harness when focus is on a displayed one).
			if (!shouldClearDisplayedBadge(req, displayedH)) return;
			void writePending(roomsRef, displayedH, 0, room.key);
		};
		const focus = createWindowFocusState(windowFocusedRef.current);
		// The first read asks the shell's native check: `win.isFocused()`
		// can answer false in a focused window right after startup (#1091).
		const readInitialFocus = () => {
			void invoke<boolean>("window_is_focused")
				.catch(() => win.isFocused())
				.then((f) => {
					focus.applyInitial(f);
					windowFocusedRef.current = focus.current();
				})
				.catch((err: unknown) => {
					const msg = err instanceof Error ? err.message : String(err);
					console.warn("[skein] window focus read failed:", msg);
				});
		};
		// Read only once the listener is registered, so a blur in between
		// is not lost. A failed registration still gets the read.
		void win
			.onFocusChanged(({ payload }) => {
				focus.applyEvent(payload);
				windowFocusedRef.current = focus.current();
				if (payload) clearDisplayedHarnessPending();
			})
			.then(
				(u) => {
					if (disposed) return u();
					unlisten = u;
					readInitialFocus();
				},
				(err: unknown) => {
					const msg = err instanceof Error ? err.message : String(err);
					console.warn("[skein] window focus listener failed:", msg);
					readInitialFocus();
				},
			);
		// Permission flow: prompt once on first run if the user
		// hasn't decided yet. The OS remembers the choice and
		// future `isPermissionGranted` calls return granted/denied
		// without re-prompting.
		void (async () => {
			try {
				const granted = await isPermissionGranted();
				if (granted) {
					notificationPermissionRef.current = "granted";
					return;
				}
				const result = await requestPermission();
				notificationPermissionRef.current = result === "granted" ? "granted" : "denied";
			} catch (err: unknown) {
				const msg = err instanceof Error ? err.message : String(err);
				console.warn("[skein] notification permission flow failed:", msg);
			}
		})();
		return () => {
			disposed = true;
			unlisten?.();
		};
	}, []);
}
