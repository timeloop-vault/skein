// What a rejected daemon argv call looks like to the user (#730). The argv
// builders used to be pure TypeScript and could not fail; now each awaits
// `harness_fresh_cmd`. The restart path (a room command since #759) answers
// with a refusal (useHarnessActions.ts); the actions that have no result to
// return (add harness, new room) push the same kind of "info" toast through
// a late-bound sink, because the toast stack lives in a hook that is mounted
// after the ones that need it. Reopen is a daemon room command since #758
// batch 2 and reports through `reportRoomCommandFailure`.

import type { RoomKey } from "./daemonKeys.ts";
import type { NewToast } from "./toastStack.ts";
import type { Harness, Room } from "./types.ts";

/** A daemon argv call rejected. Thrown by the creation paths so an agent-API
 *  request is answered with it (useAgentRequests.ts' catch) while user
 *  entry points turn it into a toast. */
export class ArgvPrepareError extends Error {
	constructor(readonly detail: string) {
		super(`internal: couldn't prepare the harness command (${detail})`);
		this.name = "ArgvPrepareError";
	}
}

/** Run a daemon argv call, logging a rejection and rethrowing it as an
 *  `ArgvPrepareError`. */
export async function prepareOrThrow<T>(what: string, call: () => Promise<T>): Promise<T> {
	try {
		return await call();
	} catch (err) {
		if (err instanceof ArgvPrepareError) throw err;
		console.error(`[skein] ${what} failed:`, err);
		throw new ArgvPrepareError(err instanceof Error ? err.message : String(err));
	}
}

/** The toast for a refused action; the same wording style as restart's.
 *  `reason` replaces the argv wording for a daemon room command that was
 *  refused or never reached (no argv is prepared by the client there). */
export function argvFailureToast(
	action: string,
	room: Pick<Room, "key" | "name">,
	harness: Pick<Harness, "key" | "kind" | "name"> | undefined,
	now: number,
	rand: number,
	reason?: string,
): NewToast {
	return {
		id: `t_${now}_${rand.toString(36).slice(2, 8)}`,
		room: room.key,
		harness: harness?.key ?? null,
		kind: harness?.kind ?? "byoh",
		roomName: room.name,
		harnessName: harness?.name ?? "",
		state: "info",
		message: `Can't ${action}: ${reason ?? "couldn't prepare the harness command"}`,
	};
}

let sink: ((toast: NewToast) => void) | null = null;

/** App.tsx wires the toast stack's `pushToast` in once it exists. */
export function setArgvFailureSink(fn: ((toast: NewToast) => void) | null): void {
	sink = fn;
}

/** Tell the user an action was refused. No room to attach it to (a brand
 *  new room that never existed, an empty app) = log only. */
export function reportArgvFailure(
	action: string,
	err: unknown,
	room: Pick<Room, "key" | "name"> | undefined,
	harness?: Pick<Harness, "key" | "kind" | "name">,
): void {
	console.error(`[skein] can't ${action}:`, err);
	if (!room || !sink) return;
	sink(argvFailureToast(action, room, harness, Date.now(), Math.random()));
}

const noticeToast = (message: string, room: RoomKey | null): NewToast => ({
	id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
	room,
	harness: null,
	kind: "byoh",
	roomName: "",
	harnessName: "",
	state: "info",
	message,
});

/** An info toast with `message` as given, for a room known only by key (#991:
 *  a path link in a remote room that cannot be opened). Same sink; no sink =
 *  log only. */
export function reportRoomNotice(message: string, room: RoomKey | null): void {
	console.info(`[skein] ${message}`);
	sink?.(noticeToast(message, room));
}

/** #449: a notice about a room with no harness to name, titled by the room's
 *  name. `room` is the click target, `null` when there is no room to go to. */
export function reportTitledNotice(title: string, body: string, room: RoomKey | null): void {
	console.info(`[skein] ${title}: ${body}`);
	sink?.({ ...noticeToast(body, room), roomName: title, plain: true });
}

/** The wording for a daemon room command that failed. */
export function daemonRefusalReason(err: unknown): string {
	const text = (err instanceof Error ? err.message : String(err ?? "")).trim();
	// executeRoomCommands already words a refusal "the daemon refused <type>: <reason>".
	const bare = text.replace(/^the daemon refused \S+: /, "");
	return bare ? `the daemon refused: ${bare}` : "the daemon refused or could not be reached";
}

/** Tell the user an action failed for a reason that is not a daemon refusal
 *  (a timeout). The text is used as given: "Can't <action>: <reason>". */
export function reportActionFailure(
	action: string,
	reason: string,
	room: Pick<Room, "key" | "name"> | undefined,
): void {
	console.error(`[skein] can't ${action}: ${reason}`);
	if (!room || !sink) return;
	sink(argvFailureToast(action, room, undefined, Date.now(), Math.random(), reason));
}

/** Tell the user a daemon room command (reopen, ...) was refused or never
 *  reached the daemon. Same sink as `reportArgvFailure`. */
export function reportRoomCommandFailure(
	action: string,
	err: unknown,
	room: Pick<Room, "key" | "name"> | undefined,
): void {
	console.error(`[skein] can't ${action}:`, err);
	if (!room || !sink) return;
	sink(
		argvFailureToast(action, room, undefined, Date.now(), Math.random(), daemonRefusalReason(err)),
	);
}
