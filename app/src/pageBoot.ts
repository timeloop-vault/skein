// Page boot (#902, #933): before the main window renders anything, ask the
// shell for this page's generation. Streams opened by an older page, even
// ones whose call is still in flight at a webview reload, are closed by the
// shell because their generation is older; every stream-opening command
// carries `pageGen` so the shell can tell.

import { invoke } from "@tauri-apps/api/core";

type Invoke = <T>(cmd: string) => Promise<T>;

let generation: number | undefined;

/** This page's generation, or undefined before the reset replied or when it failed. */
export function pageGeneration(): number | undefined {
	return generation;
}

/** The `pageGen` argument for a stream-opening command: omitted when unknown. */
export function pageGenArg(): { pageGen?: number } {
	return generation === undefined ? {} : { pageGen: generation };
}

/// Resolves when it is safe to render. The reset must be handled before this
/// page opens any stream, so waiting for the reply keeps the order. A failure
/// is logged, leaves the generation unknown and never blocks the app.
export async function resetPageStreams(call: Invoke = invoke): Promise<void> {
	try {
		generation = await call<number>("page_streams_reset");
	} catch (e) {
		generation = undefined;
		console.warn("[skein] page_streams_reset failed", e);
	}
}
