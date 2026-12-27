// Texts Claude Code writes for itself or for the model, recognised so the view
// does not show them as somebody's words (#1151). Strings from Claude Code
// 2.1.358; one that changes upstream only falls back to showing the raw text.

import type { JsonValue, ToolCall } from "./types.ts";

/** The user-role row written when a turn is cancelled. The whole message must
 *  match, as in `is_interrupt_marker` (skein-harness, claude/inputs.rs). */
export const isInterruptMarker = (text: string): boolean =>
	/^\s*\[Request interrupted by user(?: for tool use)?\]\s*$/.test(text);

/** The reply Claude Code fills in after a turn that never got one. The model's
 *  own messages have a `msg_` id, so one that says the same is not matched. */
export const isFillerReply = (text: string, messageId: string | undefined): boolean =>
	text.trim() === "No response requested." &&
	messageId !== undefined &&
	!messageId.startsWith("msg_");

/** Live cancels: what the adapter reports in `_meta.claudeCode`. A dialog
 *  answered No and a permission rule are both `permission-rule`: not cancels. */
const CANCEL_KINDS: ReadonlySet<JsonValue> = new Set(["user-rejected", "interrupted", "cancelled"]);

/** Replayed calls have no such field, only the text for the model. A rejection
 *  with the user's own words ("... the user said:") does not match: they stay visible. */
const CANCEL_TEXT =
	/^The user doesn't want to (?:proceed with this tool use|take this action right now)\.(?: The tool use was rejected \([^)]*\)\.)? STOP what you are doing/;

const field = (v: JsonValue | undefined, name: string): JsonValue | undefined =>
	v !== null && typeof v === "object" && !Array.isArray(v) ? v[name] : undefined;

/** The adapter's text for a dialog the user answered No, live and replayed. A
 *  call a permission rule blocked has another text, which stays visible. */
const REFUSED_TEXT = "User refused permission to run tool";

/** How the user stopped a call, null when they did not. ACP has no status for
 *  either and sends `failed`; the result is then a text for the model. */
export function stoppedByUser(call: ToolCall): "cancelled" | "refused" | null {
	if (call.status !== "failed") return null;
	if (call.rawOutput === REFUSED_TEXT) return "refused";
	const kind = field(field(call.meta, "claudeCode"), "nonExecutionKind");
	const cancelled =
		kind !== undefined
			? CANCEL_KINDS.has(kind)
			: typeof call.rawOutput === "string" && CANCEL_TEXT.test(call.rawOutput);
	return cancelled ? "cancelled" : null;
}
