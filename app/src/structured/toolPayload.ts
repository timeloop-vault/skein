// Maps an ACP tool call onto the payload shape Live Context's `ToolFamilyRow`
// renders (the `harness_actions` row shape, see harness_actions_claude.rs
// `build_tool_action`), so the structured view reuses those rows unchanged.

import type { PlanGroup, PlanItem } from "../liveContext/planItems.ts";
import { normalizeResultString } from "../liveContext/toolShared.ts";
import { stoppedByUser } from "./claudeRows.ts";
import { diffCounts, diffLines } from "./diffText.ts";
import type { JsonValue, PlanEntry, ToolCall, ToolKind } from "./types.ts";

export type ToolRowKind = "tool_call" | "patch" | "plan_change";

const PATCH_TOOLS = new Set(["Edit", "Write", "MultiEdit"]);
const PLAN_TOOLS = new Set(["TaskCreate", "TaskUpdate", "TodoWrite"]);

const KIND_TOOL: Record<ToolKind, string> = {
	read: "Read",
	edit: "Edit",
	delete: "Delete",
	move: "Move",
	search: "Grep",
	execute: "Bash",
	think: "Think",
	fetch: "WebFetch",
	switch_mode: "ExitPlanMode",
	other: "Tool",
};

const asObject = (v: JsonValue | undefined): Record<string, JsonValue> | undefined =>
	v !== null && typeof v === "object" && !Array.isArray(v) ? v : undefined;

/** The tool's own name: the call's, else the adapter's `_meta`, else derived from the kind. */
export function toolName(call: ToolCall): string {
	if (call.name) return call.name;
	const fromMeta = asObject(asObject(call.meta)?.claudeCode)?.toolName;
	if (typeof fromMeta === "string" && fromMeta) return fromMeta;
	return KIND_TOOL[call.kind];
}

function contentText(call: ToolCall): string | undefined {
	const parts: string[] = [];
	for (const c of call.content) {
		if (c.type === "content" && c.content.type === "text") parts.push(c.content.text);
	}
	return parts.length > 0 ? parts.join("\n") : undefined;
}

/** A surrounding ```console / ``` fence the adapter wraps shell output in. */
export function stripFence(text: string): string {
	const m = /^```[\w-]*\r?\n([\s\S]*?)\r?\n?```\s*$/.exec(text);
	return m?.[1] ?? text;
}

/** True for a shell call, whose text content before completion is only its description. */
export const isShellCall = (call: ToolCall, tool: string): boolean =>
	call.kind === "execute" || tool === "Bash" || tool === "PowerShell";

export const isDone = (call: ToolCall): boolean =>
	call.status === "completed" || call.status === "failed";

/** The adapter's `toolResponse` stdout/stderr, in the shape Live Context's BashRow reads. */
function shellResponse(call: ToolCall): { stdout: string; stderr: string } | undefined {
	const r = asObject(asObject(asObject(call.meta)?.claudeCode)?.toolResponse);
	if (!r) return undefined;
	const { stdout, stderr } = r;
	if (typeof stdout !== "string" && typeof stderr !== "string") return undefined;
	return {
		stdout: typeof stdout === "string" ? stdout : "",
		stderr: typeof stderr === "string" ? stderr : "",
	};
}

function resultOf(call: ToolCall): JsonValue | undefined {
	if (stoppedByUser(call)) return undefined; // the text is for the model, not output
	const response = shellResponse(call);
	if (response) return response;
	const out = call.rawOutput;
	if (typeof out === "string") return out;
	if (out !== undefined && out !== null) return out;
	if (isShellCall(call, toolName(call))) {
		// Before completion the text is the description, not output.
		const text = isDone(call) ? contentText(call) : undefined;
		return text === undefined ? undefined : stripFence(text);
	}
	return contentText(call);
}

/** The text Live Context's BashRow/ReadRow measure and show for this call's
 *  result (workRows.tsx `bashOutput`): stdout with stderr appended, or the
 *  plain string. Empty when the result has no text. */
export function resultText(call: ToolCall): string {
	const result = resultOf(call);
	if (typeof result === "string") return result;
	const r = asObject(result);
	if (!r) return "";
	if (typeof r.stdout === "string" || typeof r.stderr === "string") {
		const out = typeof r.stdout === "string" ? r.stdout : "";
		const err = typeof r.stderr === "string" ? r.stderr : "";
		return err.trim() ? `${out}${out ? "\n" : ""}${err}` : out;
	}
	return normalizeResultString(r);
}

function filesOf(call: ToolCall): string[] {
	const files: string[] = [];
	const add = (p: unknown) => {
		if (typeof p === "string" && p && !files.includes(p)) files.push(p);
	};
	for (const c of call.content) if (c.type === "diff") add(c.path);
	add(asObject(call.rawInput)?.file_path);
	for (const l of call.locations) add(l.path);
	return files;
}

export function toolRowInput(call: ToolCall): {
	kind: ToolRowKind;
	payload: Record<string, unknown>;
} {
	const tool = toolName(call);
	// Live Context's question row always says "user chose", so a question the user
	// stopped keeps the error row, without a text.
	const failed = call.status === "failed" && (!stoppedByUser(call) || tool === "AskUserQuestion");
	const payload: Record<string, unknown> = {
		tool,
		input: call.rawInput ?? {},
		is_error: failed,
	};
	const result = resultOf(call);
	if (result !== undefined) payload.result = result;
	if (failed) {
		const text = typeof result === "string" ? result : contentText(call);
		if (text && !stoppedByUser(call)) payload.error = text;
	}

	const diffs = call.content.flatMap((c) => (c.type === "diff" ? [c] : []));
	if (PATCH_TOOLS.has(tool) || diffs.length > 0) {
		payload.files = filesOf(call);
		if (diffs.length > 0) {
			let additions = 0;
			let deletions = 0;
			for (const d of diffs) {
				const counts = diffCounts(diffLines(d.oldText, d.newText));
				additions += counts.additions;
				deletions += counts.deletions;
			}
			payload.patch_info = { additions, deletions };
		}
		return { kind: "patch", payload };
	}
	return { kind: PLAN_TOOLS.has(tool) ? "plan_change" : "tool_call", payload };
}

/** ACP plan entries as one Plan card group. */
export function acpPlanToGroups(entries: PlanEntry[], harnessId: string): PlanGroup[] {
	if (entries.length === 0) return [];
	const items: PlanItem[] = entries.map((e, i) => {
		const item: PlanItem = {
			key: `${harnessId}-${i}`,
			status: e.status === "completed" ? "done" : e.status === "in_progress" ? "now" : "next",
			text: e.content,
		};
		if (e.priority === "high") item.priority = "high";
		else if (e.priority === "medium") item.priority = "med";
		return item;
	});
	return [{ harnessId, harnessKind: "claude", items }];
}
