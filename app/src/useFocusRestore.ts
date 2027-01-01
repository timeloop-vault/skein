// Focus return for transient overlays (modals, palettes, dialogs).
//
// When a modal opens it (correctly) takes keyboard focus. When it
// closes, focus is left wherever the close action happened to be —
// often a button (the X) or `document.body` (after Esc / outside-
// click). The user then can't type into the terminal until they
// click it again.
//
// First-try implementation captured `document.activeElement` on
// mount and restored on unmount, but that only worked when the
// modal was opened by a shortcut from a focused terminal — opening
// via the cog button (or any non-terminal trigger) captured the
// button instead, and "restoring" put focus right back on the
// button, not the terminal. The daily-driver intent is unambiguous:
// after dismissing an overlay, you want to keep typing.
//
// Approach now: dispatch a window-level `skein:overlay-closed`
// event on unmount. `LiveTerminal` listens and, if it's the
// currently-visible terminal, refocuses its xterm. That makes
// every overlay-close path (Esc, X button, backdrop click,
// programmatic close) end up in the same place — the active
// terminal — regardless of where focus was when the overlay opened.
// Issue #33.
//
// The exception: an overlay closed while another modal is still open (a
// confirm dialog asked from inside Settings). The terminal is behind that
// modal, so no event is sent, and focus goes back to the control that had it
// when the overlay opened, if that control is in a modal.

import { useEffect } from "react";

export const OVERLAY_CLOSED_EVENT = "skein:overlay-closed";

/** True when focus is on no element: nothing, or the document body. */
export function nothingHasFocus(active: unknown, body: unknown): boolean {
	return active === null || active === body;
}

const MODAL_SELECTOR = ".sk-modal-bg";

export type CloseFocus = "terminal" | "opener" | "leave";

export function focusOnClose(modalStillOpen: boolean, openerInModal: boolean): CloseFocus {
	if (!modalStillOpen) return "terminal";
	return openerInModal ? "opener" : "leave";
}

export function useFocusRestore(): void {
	useEffect(() => {
		// Read before any later effect moves focus into the overlay.
		const opener = document.activeElement;
		return () => {
			// The closing overlay has left the DOM by now.
			const target = focusOnClose(
				document.querySelector(MODAL_SELECTOR) !== null,
				opener?.isConnected === true && opener.closest(MODAL_SELECTOR) !== null,
			);
			if (target === "terminal") window.dispatchEvent(new Event(OVERLAY_CLOSED_EVENT));
			else if (target === "opener") (opener as HTMLElement).focus();
		};
	}, []);
}
