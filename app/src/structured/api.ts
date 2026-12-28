// Thin API over the daemon's structured (ACP) harness commands (#938): the
// stream, the permission dialogs and questions, the turn cancel, folder trust and
// the front-end switch.
// No state lives here; Tauri access goes through `StructuredDeps` so tests
// run without it.

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { type HarnessKey, type RoomKey, splitHarnessKey, splitRoomKey } from "../daemonKeys.ts";
import { pageGenArg } from "../pageBoot.ts";
import { type CommandDeps, executeRoomCommands, type RoomCommand } from "../roomCommands.ts";
import type {
	FolderTrustReport,
	PendingDialog,
	PendingQuestion,
	PermissionAnswer,
	QuestionAnswer,
	StructuredAttached,
	StructuredPermissionsChanged,
	StructuredQuestionsChanged,
	StructuredStreamItem,
} from "./types.ts";

export const STRUCTURED_PERMISSIONS_EVENT = "skein://structured-permissions";
export const STRUCTURED_QUESTIONS_EVENT = "skein://structured-questions";

/** A channel as this module uses it: the handler Tauri fills in. */
export interface ItemChannel {
	onmessage: (item: StructuredStreamItem) => void;
}

export interface StructuredDeps {
	invoke: <T>(command: string, args: Record<string, unknown>) => Promise<T>;
	newChannel: () => ItemChannel;
	pageGen: () => { pageGen?: number };
	listen: (
		event: string,
		handler: (payload: StructuredPermissionsChanged) => void,
	) => Promise<UnlistenFn>;
}

export const defaultStructuredDeps: StructuredDeps = {
	invoke: <T>(command: string, args: Record<string, unknown>) => invoke<T>(command, args),
	newChannel: () => new Channel<StructuredStreamItem>(),
	pageGen: pageGenArg,
	listen: (event, handler) =>
		listen<StructuredPermissionsChanged>(event, (e) => handler(e.payload)),
};

/**
 * Attach to a structured harness's stream. Resolves once the daemon has
 * accepted the attach; the returned function unsubscribes.
 *
 * Contract of the items, in order:
 * 1. `attached` is always first (`truncated`: the oldest history was lost to
 *    the daemon's log cap).
 * 2. The daemon's replay log, in `seq` order.
 * 3. `live`; everything after it is new.
 * `seq` is strictly increasing per harness for the daemon's lifetime. A
 * `started` item means the log was cleared (a new session): a consumer
 * resets its state on `attached` and on `started`.
 *
 * Unsubscribe stops delivery at once, then detaches; calling it twice
 * detaches once. A detach failure rejects the first call only.
 */
export async function subscribeStructured(
	harness: HarnessKey,
	onItem: (item: StructuredStreamItem) => void,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<() => Promise<void>> {
	const { daemon, harnessId } = splitHarnessKey(harness);
	let closed = false;
	const channel = deps.newChannel();
	channel.onmessage = (item) => {
		if (!closed) onItem(item);
	};
	const { attachId } = await deps.invoke<StructuredAttached>("structured_attach", {
		harnessId,
		daemon,
		onItem: channel,
		...deps.pageGen(),
	});
	let detached: Promise<void> | undefined;
	const unsubscribe = (): Promise<void> => {
		closed = true;
		detached ??= deps
			.invoke<null>("structured_detach", { harnessId, attachId, daemon })
			.then(() => undefined);
		return detached;
	};
	return unsubscribe;
}

export const listStructuredPermissions = (
	harness: HarnessKey,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<PendingDialog[]> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	return deps.invoke<PendingDialog[]>("structured_permissions", { harnessId, daemon });
};

export const answerStructuredPermission = async (
	harness: HarnessKey,
	requestId: string | number,
	outcome: PermissionAnswer,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<void> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	await deps.invoke<null>("structured_permission_answer", {
		harnessId,
		requestId,
		outcome,
		daemon,
	});
};

export const listStructuredQuestions = (
	harness: HarnessKey,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<PendingQuestion[]> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	return deps.invoke<PendingQuestion[]>("structured_questions", { harnessId, daemon });
};

/** Answer or decline one question call. Rejects with the daemon's
 *  `<code>: <sentence>` error. */
export const answerStructuredQuestion = async (
	harness: HarnessKey,
	questionId: string,
	outcome: QuestionAnswer,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<void> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	await deps.invoke<null>("structured_question_answer", {
		harnessId,
		questionId,
		outcome,
		daemon,
	});
};

export const cancelStructuredTurn = async (
	harness: HarnessKey,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<void> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	await deps.invoke<null>("structured_cancel_turn", { harnessId, daemon });
};

/** Set one session config option (mode, model, ...). Rejects with the daemon's error. */
export const setStructuredConfigOption = async (
	harness: HarnessKey,
	configId: string,
	value: string,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<void> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	await deps.invoke<null>("structured_set_config_option", { harnessId, configId, value, daemon });
};

/** Whether the harness's folder is trusted, and what it brings (#1120). */
export const readFolderTrust = (
	harness: HarnessKey,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<FolderTrustReport> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	return deps.invoke<FolderTrustReport>("structured_folder_trust", { harnessId, daemon });
};

/** Trust the folder and start the harness; `token` is the report's. Rejects
 *  with the daemon's error. */
export const acceptFolderTrust = async (
	harness: HarnessKey,
	token: string,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<void> => {
	const { daemon, harnessId } = splitHarnessKey(harness);
	await deps.invoke<null>("structured_folder_trust_accept", { harnessId, token, daemon });
};

/** Listen for a harness's dialogs changing (open or answered). Re-read with
 *  `listStructuredPermissions`: the event carries only the count. */
export const onStructuredPermissionsChanged = (
	cb: (payload: StructuredPermissionsChanged) => void,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<UnlistenFn> => deps.listen(STRUCTURED_PERMISSIONS_EVENT, cb);

/** Listen for a harness's questions changing. Re-read with
 *  `listStructuredQuestions`: the event carries only the count. */
export const onStructuredQuestionsChanged = (
	cb: (payload: StructuredQuestionsChanged) => void,
	deps: StructuredDeps = defaultStructuredDeps,
): Promise<UnlistenFn> => deps.listen(STRUCTURED_QUESTIONS_EVENT, cb);

/** The command's ids are bare: the daemon that gets it is named by the call. */
export const setHarnessFrontEndCommand = (
	roomId: string,
	harnessId: string,
	frontEnd: "pty" | "structured",
): RoomCommand => ({ type: "setHarnessFrontEnd", roomId, harnessId, frontEnd });

/** Switch a harness between the PTY and the structured front-end. Throws when
 *  the daemon refuses (e.g. `invalid_front_end` for a kind other than claude). */
export const setHarnessFrontEnd = (
	room: RoomKey,
	harness: HarnessKey,
	frontEnd: "pty" | "structured",
	deps?: CommandDeps,
): Promise<void> => {
	const { daemon, roomId } = splitRoomKey(room);
	const { harnessId } = splitHarnessKey(harness);
	return executeRoomCommands(
		daemon,
		[setHarnessFrontEndCommand(roomId, harnessId, frontEnd)],
		deps,
	);
};
