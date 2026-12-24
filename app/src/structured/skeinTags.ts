// Skein's own stream updates, sent in the `unknown {tag, raw}` shape (#946,
// #964): the brackets around a resumed session's replayed history, and a
// failed session start. A missing or malformed `raw` reads as its default.

import type { JsonValue } from "./types.ts";

export const HISTORY_BEGIN_TAG = "skein_history_begin";
export const HISTORY_END_TAG = "skein_history_end";
export const START_FAILED_TAG = "skein_start_failed";

const field = (raw: JsonValue | undefined, name: string): JsonValue | undefined =>
	typeof raw === "object" && raw !== null && !Array.isArray(raw) ? raw[name] : undefined;

/** `skein_history_begin`: older messages were left out of the replay. */
export function historyTruncated(raw: JsonValue | undefined): boolean {
	return field(raw, "truncated") === true;
}

/** `skein_start_failed`: the daemon's user-facing sentence. */
export function startFailedMessage(raw: JsonValue | undefined): string {
	const message = field(raw, "message");
	return typeof message === "string" && message !== "" ? message : "unknown reason";
}

export type StartFailedCode = "folder_untrusted" | "folder_trust_unreadable";

/** `skein_start_failed`: set for a folder-trust refusal, null otherwise. */
export function startFailedCode(raw: JsonValue | undefined): StartFailedCode | null {
	const code = field(raw, "code");
	return code === "folder_untrusted" || code === "folder_trust_unreadable" ? code : null;
}
