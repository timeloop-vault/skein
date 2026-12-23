// The words on a pending room's card and tab (#449), and which placeholder is
// on screen. Pure.

import type { PendingRoom } from "./pendingRooms.ts";

export interface PendingCardText {
	heading: string;
	status: string;
	lines: string[];
	/** Muted line under the rest; empty when there is nothing to add. */
	note: string;
	canRetry: boolean;
}

const KEEP_WORKING = "You can keep working in other rooms. This room opens when it is ready.";

/** `hostName` is set only for a room on a remote host. */
export const pendingCardText = (room: PendingRoom, hostName: string | null): PendingCardText => {
	const heading = room.name;
	// Kept on a failure: they say which path the reason is about.
	const facts = [
		`Branch ${room.branch} from ${room.baseBranch}`,
		`Folder ${room.worktreePath}`,
		...(hostName === null ? [] : [`Host ${hostName}`]),
	];
	if (room.state === "failed") {
		return room.step === "worktree"
			? {
					heading,
					status: "Could not create the worktree",
					lines: facts,
					note: "Nothing was created.",
					canRetry: true,
				}
			: {
					heading,
					status: "The worktree was created, but the room could not be opened",
					lines: facts,
					note: `The worktree at ${room.worktreePath} is kept. Dismiss leaves it on disk.`,
					canRetry: true,
				};
	}
	if (room.step === "room") {
		return {
			heading,
			status: "Worktree created. Starting the room…",
			lines: [],
			note: KEEP_WORKING,
			canRetry: false,
		};
	}
	return {
		heading,
		status: "Creating worktree…",
		lines: facts,
		note: KEEP_WORKING,
		canRetry: false,
	};
};

/** The body of the toast for a settled room the user was not watching. */
export const pendingNoticeBody = (room: PendingRoom): string => {
	if (room.state !== "failed") return "Room is ready";
	const what =
		room.step === "worktree" ? "Could not create the worktree" : "Could not open the room";
	return room.error ? `${what}: ${room.error}` : what;
};

export const pendingTabTitle = (room: PendingRoom): string => {
	if (room.state === "failed") {
		return room.step === "worktree" ? "Worktree creation failed" : "Room creation failed";
	}
	return room.step === "worktree" ? "Creating worktree…" : "Creating room…";
};

/**
 * The placeholder in the main area: the viewed one, if it still exists. With
 * no rooms to show instead, the first pending one stands in, so a running or
 * failed job is never hidden behind the empty state.
 */
export const shownPending = (
	pending: readonly PendingRoom[],
	viewedId: string | null,
	hasRooms: boolean,
): PendingRoom | null =>
	pending.find((r) => r.id === viewedId) ?? (hasRooms ? null : (pending[0] ?? null));
