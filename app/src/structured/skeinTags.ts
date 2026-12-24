// Skein's own stream updates, sent in the `unknown {tag, raw}` shape (#946,
// #964, #963): the brackets around a resumed session's replayed history, a
// failed session start and a dropped saved option. A missing or malformed
// `raw` reads as its default.

import type { JsonValue } from "./types.ts";

export const HISTORY_BEGIN_TAG = "skein_history_begin";
export const HISTORY_END_TAG = "skein_history_end";
export const START_FAILED_TAG = "skein_start_failed";
export const OPTION_DROPPED_TAG = "skein_option_dropped";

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

export interface OptionDropped {
	/** The config option's id (`model`, `effort`). */
	configId: string;
	/** The saved value the adapter no longer accepts. */
	value: string;
	/** The value the session uses instead. */
	current?: string;
}

/** `skein_option_dropped`; null on a malformed `raw`. */
export function optionDropped(raw: JsonValue | undefined): OptionDropped | null {
	const configId = field(raw, "configId");
	const value = field(raw, "value");
	const current = field(raw, "current");
	if (typeof configId !== "string" || configId === "") return null;
	if (typeof value !== "string" || value === "") return null;
	if (current !== undefined && typeof current !== "string") return null;
	return { configId, value, ...(current ? { current } : {}) };
}

export type StartFailedCode = "folder_untrusted" | "folder_trust_unreadable";

/** `skein_start_failed`: set for a folder-trust refusal, null otherwise. */
export function startFailedCode(raw: JsonValue | undefined): StartFailedCode | null {
	const code = field(raw, "code");
	return code === "folder_untrusted" || code === "folder_trust_unreadable" ? code : null;
}
