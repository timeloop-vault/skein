// Page boot (#902): before the main window renders anything, ask the shell to
// close the daemon streams the previous page (before a webview reload) left
// open.

import { invoke } from "@tauri-apps/api/core";

type Invoke = <T>(cmd: string) => Promise<T>;

/// Resolves when it is safe to render. The reset must be handled before this
/// page opens any stream, otherwise it could close the new page's own
/// streams; waiting for the reply is what guarantees the order. A failure is
/// logged and never blocks the app.
export async function resetPageStreams(call: Invoke = invoke): Promise<void> {
	try {
		await call<number>("page_streams_reset");
	} catch (e) {
		console.warn("[skein] page_streams_reset failed", e);
	}
}
