// Pure decisions behind useHarnessNotifications (#459): which phase
// transitions are notify-worthy, how a transition is worded, and the
// rooms/toasts reductions the badge and clear-on-view effects apply.
// No React, no Tauri — table-testable.

import { type HarnessKey, type RoomKey, splitHarnessKey } from "./daemonKeys.ts";
import {
	type ActivityPhase,
	TRANSITION_SOURCE,
	type TransitionSource,
} from "./harnessActivityTypes.ts";
import type { OsNotifyTarget } from "./osNotifyClick.ts";
import type { ToastEntry } from "./toastStack.ts";
import type { Room } from "./types.ts";

export type ToastState = "idle" | "exited" | "waiting" | "permission";

export type TransitionClass = {
	becameWaiting: boolean;
	becamePermission: boolean;
	wasWorking: boolean;
	becamePassive: boolean;
};

// Three trigger classes:
// • `running|idle → waiting` — a harness-native adapter (L2c) reported the
//   agent went from doing work to awaiting user input. Notify-worthy
//   regardless of hasUserInput, since "Claude is now blocked on you" is
//   real news even for a freshly-spawned harness (e.g. first-launch trust
//   prompts). `spawning → waiting` is excluded: that's the synthetic
//   initial-state transition the adapter emits when probing the JSONL on
//   attach. Pre-existing waiting state isn't a notification — it was true
//   before Skein started and the blue dot itself conveys it. Without this
//   gate every Skein restart would badge every Claude room that was
//   sitting at a prompt before shutdown.
// • `* → permission` (#86) — a harness is now blocked on a permission
//   dialog. Notify-worthy unconditionally, same as becameWaiting and for
//   the same reason: there's no replayed permission on boot (Claude's
//   PermissionRequest hook only fires live, mid-session; opencode's
//   pending sets start empty on every fresh connect), so there's no
//   spawning-exclusion case to guard against here.
// • working → passive (running|spawning → idle|exited). The pre-L2c
//   surface: agent went quiet. The hasUserInput gate (applied by the
//   caller) keeps the spawn-banner cycle on every Skein restart from
//   lighting up every room.
export function classifyTransition(from: ActivityPhase, to: ActivityPhase): TransitionClass {
	return {
		becameWaiting: to === "waiting" && (from === "running" || from === "idle"),
		becamePermission: to === "permission",
		wasWorking: from === "running" || from === "spawning",
		becamePassive: to === "idle" || to === "exited",
	};
}

// #175: an opencode reconnect baseline is a guess at idle, never news.
export function isNotifiable(c: TransitionClass, source?: TransitionSource): boolean {
	if (source === TRANSITION_SOURCE.L2c2OpencodeBaseline) return false;
	if (source === TRANSITION_SOURCE.Reattached) return false; // #731
	return c.becameWaiting || c.becamePermission || (c.wasWorking && c.becamePassive);
}

// "waiting"/"permission" wording surfaces the L2c case in toast / OS banner
// so the user knows the agent wants something from them — not that it
// finished. The ToastEntry's `state` field flows into the existing toast
// component, which renders "permission" as "needs permission" (+ tool)
// rather than verbatim (#86).
export function toastState(to: ActivityPhase): ToastState {
	return to === "waiting"
		? "waiting"
		: to === "permission"
			? "permission"
			: to === "idle"
				? "idle"
				: "exited";
}

export function osNotificationLabel(
	state: ToastState,
	delegationNote: string | null,
	permissionAgentType: string | null,
	permissionTool: string | null,
	question = false,
): string {
	const parts = [permissionAgentType, permissionTool].filter((p): p is string => p !== null);
	// #912: a question is not a permission request; the tool is dropped.
	if (question && (state === "permission" || state === "waiting")) {
		return permissionAgentType ? `has a question (${permissionAgentType})` : "has a question";
	}
	return state === "permission"
		? `needs permission${parts.length > 0 ? ` (${parts.join(" · ")})` : ""}`
		: state === "waiting" && delegationNote
			? `${state} (${delegationNote})`
			: state;
}

/** What an OS notification for `harness` of `room` carries (#986): the bare ids
 *  and the daemon they belong to, which the click turns back into keys. */
export function osNotifyTargetOf(
	room: Pick<Room, "id" | "daemon">,
	harness: HarnessKey,
): OsNotifyTarget {
	return { daemon: room.daemon, roomId: room.id, harnessId: splitHarnessKey(harness).harnessId };
}

export function newToastId(): string {
	return `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
}

// pendingNotifications is a capped boolean (#159): 0 or 1.
// #758 batch 4: the decision only; the daemon writes it and the state
// follows `rooms-changed`.
export interface PendingPatch {
	room: RoomKey;
	harness: HarnessKey;
	fields: { pendingNotifications: 0 | 1 };
}

/** The patch that moves `harness`'s badge to `target`, or null when the
 *  current state already is there (set: already >= 1; clear: already 0/absent)
 *  or the harness is not in `rooms`. `force` skips the state check, for a
 *  clear that must follow a set the state does not show yet. */
export function pendingPatch(
	rooms: Room[],
	harness: HarnessKey,
	target: 0 | 1,
	room?: RoomKey,
	force = false,
): PendingPatch | null {
	const owner = rooms.find((r) =>
		room === undefined
			? r.harnesses.some((h) => h.key === harness)
			: r.key === room && r.harnesses.some((h) => h.key === harness),
	);
	const found = owner?.harnesses.find((h) => h.key === harness);
	if (!owner || !found) return null;
	const cur = found.pendingNotifications ?? 0;
	if (!force && (target === 1 ? cur >= 1 : cur === 0)) return null;
	return { room: owner.key, harness, fields: { pendingNotifications: target } };
}

// Return the same array when nothing matches so we don't trigger a
// needless re-render.
export function dropToastsFor(
	toasts: ToastEntry[],
	room: RoomKey,
	harness: HarnessKey,
): ToastEntry[] {
	const next = toasts.filter((t) => !(t.room === room && t.harness === harness));
	return next.length === toasts.length ? toasts : next;
}
