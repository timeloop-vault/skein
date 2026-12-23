// The Actions ▾ menu's refusal message (#1081): which harness it is about,
// and when it is shown or cleared. One slot, pure, so it needs no DOM to test.
// Hidden while the menu is open, which it would otherwise cover.

import type { HarnessKey } from "./daemonKeys.ts";
import type { GateResult } from "./harnessInputGate.ts";

export interface ActionsError {
	harness: HarnessKey;
	reason: string;
}

/** The stored message after a send or restart on `harness` answered. A
 *  refusal replaces whatever was there; a success clears only that
 *  harness's own message. */
export function errorAfterResult(
	current: ActionsError | undefined,
	harness: HarnessKey,
	result: GateResult,
): ActionsError | undefined {
	if (!result.ok) return { harness, reason: result.reason };
	return current?.harness === harness ? undefined : current;
}

/** The message to show while `active` is the active harness, if any. None
 *  while the menu is open; the stored message is kept. */
export function visibleError(
	current: ActionsError | undefined,
	active: HarnessKey | undefined,
	menuOpen: boolean,
): string | undefined {
	if (menuOpen) return undefined;
	return current !== undefined && current.harness === active ? current.reason : undefined;
}
