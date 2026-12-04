// A tiny external store over the active buffer's live text (#861). The text
// itself stays in CodeMirror; subscribers get a version bump and pull the
// text when they want it, so typing never puts the document in React state.

export interface DocStore {
	subscribe: (cb: () => void) => () => void;
	getVersion: () => number;
	getText: () => string;
	/** Call after the active doc changed or a different buffer became active. */
	notify: () => void;
}

export function createDocStore(readText: () => string): DocStore {
	const listeners = new Set<() => void>();
	let version = 0;
	return {
		subscribe: (cb) => {
			listeners.add(cb);
			return () => {
				listeners.delete(cb);
			};
		},
		getVersion: () => version,
		getText: readText,
		notify: () => {
			version++;
			for (const cb of [...listeners]) cb();
		},
	};
}
