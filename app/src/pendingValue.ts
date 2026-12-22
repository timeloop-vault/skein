// What a Settings field last asked to have saved (#1063). The saved value lags
// behind while a write is in flight, so "did this change?" is asked of the
// request: A, B, A before B lands still writes the second A.

export function createPendingValue<T>() {
	let last: { value: T } | null = null;
	let inFlight = 0;
	const latest = (saved: T): T => (last ? last.value : saved);
	return {
		/** The last requested value while a write is in flight, else `saved`. */
		latest,
		/** Run `write` for `value`. Once no write is left the saved value counts
		 *  again, so a failed one can be retried. */
		async track(value: T, write: () => Promise<void>): Promise<void> {
			last = { value };
			inFlight += 1;
			try {
				await write();
			} finally {
				inFlight -= 1;
				if (inFlight === 0) last = null;
			}
		},
	};
}
