// The reviewer's sign-off (#214, epic #52 D9 as corrected).
//
// Mirrors `crates/skein-daemon/src/review_surface/signoff.rs`. Every type here
// is the serde shape of a DTO over there; when one changes, both change.
// (#69 tracks generating these instead of hand-maintaining them.)
//
// This is the one fact about a review that lives nowhere but Skein.
// #213 lets the agent read the reviewer's comments; the sign-off is
// what lets it ask whether the reviewer is *done*, so it can land the
// branch the way this repository lands branches. Skein does not merge,
// push, or open pull requests — the agent does, per its own skills and
// the repo's conventions, and Skein would only guess those wrong.
//
// A sign-off approves a *commit*, not a room: it records the HEAD it
// was granted against, so an agent that commits afterwards makes its
// own approval stale rather than silently extending it.

import { invoke } from "@tauri-apps/api/core";
import { type RoomKey, splitRoomKey } from "../daemonKeys.ts";

export interface SignoffStatus {
	/** Approved, and HEAD is still what was approved. The only field a
	 *  "may I land?" decision should read. */
	approved: boolean;
	/** Approved once, but HEAD has moved past it. Never true at the
	 *  same time as `approved`. */
	stale: boolean;
	/** The sha that was approved — present for a stale sign-off too,
	 *  which is the case it matters for. */
	approvedSha?: string;
	headSha?: string;
	approvedMs?: number;
	note?: string;
	baseRef?: string;
	/** Commits between the approved sha and HEAD. Absent when the two
	 *  are not comparable — a rebase or an amend, where a number would
	 *  be a fabrication. */
	commitsSince?: number;
	/** Open threads. Never a blocker — the reviewer decides. */
	unresolvedCount: number;
	/** Open threads the agent has not claimed to have handled. */
	unaddressedCount: number;
	/** False for a room with no repository: nothing to sign off on. */
	canSignOff: boolean;
	/** False when this room needs no sign-off. An older daemon omits it,
	 *  which means required. Read it through `signoffRequired`. */
	required?: boolean;
}

export const fetchSignoff = (room: RoomKey, cwd: string): Promise<SignoffStatus> =>
	invoke<SignoffStatus>("review_signoff_status", { ...splitRoomKey(room), cwd });

export const setSignoff = (
	room: RoomKey,
	cwd: string,
	approved: boolean,
	note?: string,
): Promise<SignoffStatus> =>
	invoke<SignoffStatus>("review_set_signoff", {
		...splitRoomKey(room),
		cwd,
		approved,
		note: note ?? null,
	});

// ── derived helpers ───────────────────────────────────────────────

/// The short sha, for a control that has one line to say it in.
export const short = (sha: string | undefined): string => sha?.slice(0, 8) ?? "";

/// Whether sign-off applies at all. Only an explicit `false` turns it
/// off: a status not loaded yet, or one from an older daemon, is
/// required. Takes the Control Center's snapshot too.
export const signoffRequired = (s: { required?: boolean } | null | undefined): boolean =>
	s?.required !== false;

/// What the control reads as. Three states, because "approved" and
/// "approved, but not of this code" are different answers and
/// collapsing them is exactly the lie the head_sha column exists to
/// prevent.
export type SignoffState = "none" | "approved" | "stale";

/// `headSha` is the HEAD the scope data reports now. The status was
/// fetched earlier, so an approval it calls current can already be
/// stale: a commit in a linked worktree touches no watched file and so
/// triggers no refetch (#563). A known, different HEAD wins over the
/// fetched `approved`; an unknown one trusts the status.
///
/// A room that needs no sign-off reads as "none" whatever it recorded
/// earlier, so no lapse is shown and no land or lapsed nudge is picked.
export const signoffState = (s: SignoffStatus | undefined, headSha?: string): SignoffState => {
	if (!s || !signoffRequired(s)) return "none";
	if (s.approved) {
		return headSha !== undefined && s.approvedSha !== undefined && headSha !== s.approvedSha
			? "stale"
			: "approved";
	}
	return s.stale ? "stale" : "none";
};

/// What the inline confirmation says.
///
/// Structured rather than one string: this renders as a row inside the
/// pane, not as an OS message box, so the question, the consequence and
/// the open-thread warning each get their own treatment.
export interface Confirmation {
	question: string;
	detail: string;
	/// Present only when approving over open threads.
	openThreads?: string;
}

/// Names what is being approved and what is still open, so the reviewer
/// is never approving blind.
export function approvePrompt(s: SignoffStatus): Confirmation {
	const what = s.headSha ? short(s.headSha) : "this branch";
	const n = s.unresolvedCount;
	return {
		question: `sign off on ${what}?`,
		// Two clauses, not three sentences: the pane is one narrow
		// column and this row sits above the diff being reviewed.
		detail: "the agent may read this as clearance to land; a later commit makes it lapse.",
		...(n > 0
			? {
					openThreads: `${n} comment thread${n === 1 ? " is" : "s are"} still open — signing off does not close ${n === 1 ? "it" : "them"}`,
				}
			: {}),
	};
}

export const withdrawPrompt = (): Confirmation => ({
	question: "withdraw your sign-off?",
	detail: "the agent will read this as no longer cleared to land.",
});

/// What the pane says under a stale sign-off. The reviewer needs to
/// know their approval stopped applying and why.
///
/// A sign-off that `signoffState` derived as stale from a newer HEAD is
/// still `approved` in the fetched status, and its `commitsSince` is
/// absent or from before the move, so it says only that HEAD moved.
export function staleExplanation(s: SignoffStatus): string {
	const since = s.approved
		? "HEAD has moved since"
		: s.commitsSince === undefined
			? "the branch has been rewritten since"
			: `${s.commitsSince} commit${s.commitsSince === 1 ? "" : "s"} landed since`;
	return `approved ${short(s.approvedSha)}, but ${since} — review the new work and sign off again`;
}
