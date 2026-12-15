// Pure state of one option picker (#947): idle -> pending(value) -> idle on
// success or error(message). A success changes nothing by itself: the new
// value arrives through the update stream and the picker shows that. An error
// is shown until the next pick or until the option's current value changes.

export type PickState =
	| { kind: "idle" }
	| { kind: "pending"; value: string }
	| { kind: "error"; message: string; at: string };

export const IDLE: PickState = { kind: "idle" };

/** Picking the current value only closes: no request, no state change. */
export function shouldRequest(current: string, value: string): boolean {
	return value !== current;
}

export function startPick(value: string): PickState {
	return { kind: "pending", value };
}

/** The request resolved; the stream carries the change. */
export function pickDone(state: PickState, value: string): PickState {
	return state.kind === "pending" && state.value === value ? IDLE : state;
}

/** The request was rejected while the option stood at `current`. */
export function pickFailed(
	state: PickState,
	value: string,
	current: string,
	message: string,
): PickState {
	return state.kind === "pending" && state.value === value
		? { kind: "error", message, at: current }
		: state;
}

/** An error clears once the option's current value is no longer the one it failed at. */
export function reconcile(state: PickState, current: string | null): PickState {
	return state.kind === "error" && state.at !== current ? IDLE : state;
}

/**
 * Which edge of its button a menu of `menuWidth` aligns to, given the button's
 * and the header's horizontal extents. Left unless that runs past the header's
 * right edge; right unless that runs past its left edge; when neither fits,
 * the side that overflows less.
 */
export function menuAlign(
	button: { left: number; right: number },
	bar: { left: number; right: number },
	menuWidth: number,
): "left" | "right" {
	const overRight = Math.max(0, button.left + menuWidth - bar.right);
	const overLeft = Math.max(0, bar.left - (button.right - menuWidth));
	if (overRight === 0) return "left";
	if (overLeft === 0) return "right";
	return overRight <= overLeft ? "left" : "right";
}

/** Next index in a list of `count`, wrapping both ways; -1 stays put on an empty list. */
export function moveIndex(index: number, delta: 1 | -1, count: number): number {
	if (count <= 0) return -1;
	if (index < 0) return delta === 1 ? 0 : count - 1;
	return (index + delta + count) % count;
}
