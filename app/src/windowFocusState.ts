// Whether the window is focused, fed by one async first read and the
// focus-change events (#1091). An event can arrive before the first read
// resolves, and the older answer must not overwrite it.

export type WindowFocusState = {
	applyInitial: (value: boolean) => void;
	applyEvent: (value: boolean) => void;
	current: () => boolean;
};

export function createWindowFocusState(assumed: boolean): WindowFocusState {
	let focused = assumed;
	let sawEvent = false;
	return {
		applyInitial: (value) => {
			if (!sawEvent) focused = value;
		},
		applyEvent: (value) => {
			sawEvent = true;
			focused = value;
		},
		current: () => focused,
	};
}
