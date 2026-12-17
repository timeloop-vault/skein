// The Reopen modal's "closed ..." labels, split out of ReopenRoomModal.tsx (#986).

import type { Room } from "./types.ts";

export const formatClosed = (ms: number): string => {
	const diff = Date.now() - ms;
	if (diff < 60_000) return "just now";
	if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} min ago`;
	if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} h ago`;
	if (diff < 7 * 86_400_000) return `${Math.floor(diff / 86_400_000)} d ago`;
	return new Date(ms).toLocaleDateString();
};

// #411: "3 h ago" or, when the `close_room` agent verb closed it,
// "3 h ago · closed by <room>". Folded into one string (rather than a
// separate element) so the existing two-child `.meta` row's
// `space-between` layout doesn't need to change for a third. Falls
// back to the bare id if the closing room itself is gone (deleted
// forever since).
export const closedLabel = (room: Room, allRooms: Room[]): string => {
	if (!room.archived) return "";
	const age = formatClosed(room.archived);
	if (!room.closedBy) return age;
	const name =
		allRooms.find((r) => r.daemon === room.daemon && r.id === room.closedBy?.roomId)?.name ??
		room.closedBy.roomId;
	return `${age} · closed by ${name}`;
};
