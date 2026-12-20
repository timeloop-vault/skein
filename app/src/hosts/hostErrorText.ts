// Text for a rejected Hosts command (#987).

import { isHostError } from "./types.ts";

export function hostErrorText(e: unknown): string {
	if (!isHostError(e)) return String(e);
	if (e.code === "rate_limited" && typeof e.retryAfterSecs === "number") {
		return `${e.message} (try again in ${e.retryAfterSecs} s)`;
	}
	return e.message;
}
