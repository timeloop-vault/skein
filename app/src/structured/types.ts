// Mirrors of the structured (ACP) mode wire types (#937, #938).
//
// Rust sources, the authority (keep in lock-step; the golden tests there pin
// the JSON):
//   crates/skein-proto/src/harness_update/mod.rs      HarnessUpdate, MessageChunk, ToolCall, ToolCallUpdate
//   crates/skein-proto/src/harness_update/content.rs  ContentBlock, ToolCallContent, small enums
//   crates/skein-proto/src/structured.rs              StructuredStreamItem, PendingDialog, PermissionAnswer, PendingQuestion, QuestionAnswer
//   crates/skein-proto/src/folder_trust.rs            FolderTrustReport and its parts
//
// Optional Rust fields skipped when `None` are `field?: T` here. Fields that
// Rust always serializes (`ToolCall.kind`, `status`, `content`, `locations`)
// are required: a producer-side `#[serde(default)]` only matters on input.

/** A JSON value as the agent sent it (`requestId`, `rawInput`, `meta`, ...). */
export type JsonValue =
	| null
	| boolean
	| number
	| string
	| JsonValue[]
	| { [key: string]: JsonValue };

export type ContentBlock =
	| { type: "text"; text: string }
	/** A user's image has empty `data` and its decoded byte count in `size`. */
	| { type: "image"; data: string; mimeType: string; uri?: string; size?: number }
	| { type: "audio"; data: string; mimeType: string }
	| {
			type: "resource_link";
			name: string;
			uri: string;
			description?: string;
			mimeType?: string;
			size?: number;
			title?: string;
	  }
	| { type: "resource"; resource: JsonValue }
	| { type: "unknown"; raw: JsonValue };

export type ToolCallContent =
	| { type: "content"; content: ContentBlock }
	| { type: "diff"; path: string; oldText?: string; newText: string }
	| { type: "terminal"; terminalId: string }
	| { type: "unknown"; raw: JsonValue };

export type ToolKind =
	| "read"
	| "edit"
	| "delete"
	| "move"
	| "search"
	| "execute"
	| "think"
	| "fetch"
	| "switch_mode"
	| "other";

export type ToolCallStatus = "pending" | "in_progress" | "completed" | "failed";

export interface ToolCallLocation {
	path: string;
	line?: number;
}

export type PlanPriority = "high" | "medium" | "low";
export type PlanStatus = "pending" | "in_progress" | "completed";

export interface PlanEntry {
	content: string;
	priority: PlanPriority;
	status: PlanStatus;
}

export interface AvailableCommand {
	name: string;
	description: string;
	inputHint?: string;
}

export interface Cost {
	amount: number;
	currency: string;
}

/** Flattened into the update next to `sessionUpdate`. */
export interface MessageChunk {
	content: ContentBlock;
	messageId?: string;
	/** The tool call (a subagent's `Agent` call) this chunk belongs to. */
	parentToolCallId?: string;
}

export interface ToolCall {
	toolCallId: string;
	title: string;
	name?: string;
	kind: ToolKind;
	status: ToolCallStatus;
	content: ToolCallContent[];
	locations: ToolCallLocation[];
	rawInput?: JsonValue;
	rawOutput?: JsonValue;
	parentToolCallId?: string;
	/** The producer's raw per-kind `_meta`, unnormalized. */
	meta?: JsonValue;
}

/** An absent field is unchanged; `content` and `locations`, when present, replace. */
export interface ToolCallUpdate {
	toolCallId: string;
	title?: string;
	name?: string;
	kind?: ToolKind;
	status?: ToolCallStatus;
	content?: ToolCallContent[];
	locations?: ToolCallLocation[];
	rawInput?: JsonValue;
	rawOutput?: JsonValue;
	parentToolCallId?: string;
	meta?: JsonValue;
}

export interface PermissionOption {
	optionId: string;
	name: string;
	/** The agent's own kind string (`allow_once`, `reject_once`, ...). */
	kind: string;
}

export interface PendingDialog {
	/** The agent's JSON-RPC request id (string or number), echo it back as given. */
	requestId: string | number;
	toolCallId: string;
	title?: string;
	toolName?: string;
	agentId?: string;
	agentType?: string;
	openedAtMs: number;
	options: PermissionOption[];
}

export type PermissionAnswer = { outcome: "selected"; optionId: string } | { outcome: "cancelled" };

export interface QuestionOption {
	label: string;
	description?: string;
	/** Content to show beside the option (a mockup, a snippet). */
	preview?: string;
}

export interface QuestionItem {
	/** A short label for the question. */
	header?: string;
	question: string;
	multiSelect: boolean;
	options: QuestionOption[];
}

/** The questions of one tool call. */
export interface PendingQuestion {
	/** The daemon's own id (`q_` + 32 hex), never reused; a client answers by it. */
	id: string;
	harnessId: string;
	roomId: string;
	toolCallId: string;
	agentId?: string;
	agentType?: string;
	openedAtMs: number;
	questions: QuestionItem[];
}

export interface QuestionReply {
	/** Labels of the chosen options. */
	selected: string[];
	/** A typed answer, or a note beside the choice. */
	text?: string;
}

/** `answers` holds one reply per question, in the order they were asked. */
export type QuestionAnswer =
	| { outcome: "answered"; answers: QuestionReply[] }
	| { outcome: "declined" };

/** How a question closed. `withdrawn`: without a client's answer (the turn was
 *  cancelled, the adapter withdrew it, or the session ended). */
export type QuestionOutcome = "answered" | "declined" | "withdrawn";

export interface ConfigOptionValue {
	value: string;
	name: string;
	description?: string;
}

/** One session config option (`mode`, `model`, `effort`, ...). */
export interface ConfigOption {
	id: string;
	name: string;
	description?: string;
	category?: string;
	currentValue: string;
	options: ConfigOptionValue[];
}

export type HarnessUpdate =
	| ({ sessionUpdate: "user_message_chunk" } & MessageChunk)
	| ({ sessionUpdate: "agent_message_chunk" } & MessageChunk)
	| ({ sessionUpdate: "agent_thought_chunk" } & MessageChunk)
	| ({ sessionUpdate: "tool_call" } & ToolCall)
	| ({ sessionUpdate: "tool_call_update" } & ToolCallUpdate)
	| { sessionUpdate: "plan"; entries: PlanEntry[] }
	| { sessionUpdate: "available_commands_update"; availableCommands: AvailableCommand[] }
	| { sessionUpdate: "current_mode_update"; currentModeId: string }
	/** The FULL list of the session's config options, replacing any earlier one. */
	| { sessionUpdate: "config_option_update"; configOptions: ConfigOption[] }
	| { sessionUpdate: "usage_update"; used: number; size: number; cost?: Cost }
	/** Skein's own: the turn ended. `stopReason` is `error` when the prompt failed. */
	| { sessionUpdate: "turn_ended"; stopReason: string }
	/** Skein's own: a permission dialog opened. */
	| { sessionUpdate: "permission_request"; dialog: PendingDialog }
	/** Skein's own: the dialog with this JSON-RPC request id is gone. */
	| { sessionUpdate: "permission_resolved"; requestId: string | number }
	/** Skein's own: the agent asked the user questions (#1169). */
	| { sessionUpdate: "question_request"; question: PendingQuestion }
	/** Skein's own: the question with this `PendingQuestion.id` is gone. */
	| { sessionUpdate: "question_resolved"; id: string; outcome: QuestionOutcome }
	/** Skein's own: Skein cancelled a form request that is not a question;
	 *  `message` is that form's own text. */
	| { sessionUpdate: "form_declined"; message: string }
	/** An ACP update Skein does not model, kept raw. */
	| { sessionUpdate: "unknown"; tag: string; raw: JsonValue };

/** One item of a structured harness's stream, tagged `kind`. */
export type StructuredStreamItem =
	| { kind: "attached"; sessionId: string | null; running: boolean; truncated: boolean }
	| { kind: "started"; seq: number; sessionId: string }
	| { kind: "update"; seq: number; update: HarnessUpdate }
	| { kind: "ended"; seq: number; reason: string }
	| { kind: "live" };

/** The reply of `structured_attach`. */
export interface StructuredAttached {
	attachId: number;
}

/** Payload of `skein://structured-permissions`. */
export interface StructuredPermissionsChanged {
	/** The daemon that emitted it (the event bus tags every payload). */
	daemon: string;
	harnessId: string;
	roomId: string;
	pending: number;
	/** The per-daemon event seq the event bus stamps on every payload. */
	seq?: number;
}

/** Payload of `skein://structured-questions`: the same shape as the
 *  permissions one. */
export type StructuredQuestionsChanged = StructuredPermissionsChanged;

export type FolderTrustState = "trusted" | "untrusted" | "unreadable";

export type BringsKind =
	| "hooks"
	| "mcpServers"
	| "helpers"
	| "env"
	| "preApproved"
	| "plugins"
	| "other";

export interface BringsItem {
	label: string;
	detail?: string;
	/** The file it was found in. */
	source: string;
}

export interface BringsGroup {
	kind: BringsKind;
	/** How many were found; `items` may hold fewer. */
	total: number;
	items: BringsItem[];
}

/** The reply of `structured_folder_trust` (#1120). */
export interface FolderTrustReport {
	state: FolderTrustState;
	/** Whose record says trusted. */
	trustedBy?: "claude" | "skein";
	/** The folder a yes would trust. */
	folder: string;
	coversWorktrees: boolean;
	/** Why the state is `unreadable`. */
	reason?: string;
	brings: BringsGroup[];
	/** Files that exist but could not be inspected. */
	uninspected: string[];
	/** Names the state of the files shown; sent back with a yes. */
	token: string;
}
