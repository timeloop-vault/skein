// The strip tab of a pending room (#449): the room tab's shape, with no close,
// drag, grouping or keyboard slot.

import { pendingTabTitle } from "./pendingCardText.ts";
import type { PendingRoom } from "./pendingRooms.ts";
import "../RoomStrip.css";
import "./pendingRooms.css";

export const PendingRoomTab = ({
	room,
	active,
	onClick,
}: {
	room: PendingRoom;
	active: boolean;
	onClick: () => void;
}) => {
	const failed = room.state === "failed";
	return (
		<div
			className={`sk-tab sk-tab-pending ${failed ? "failed" : ""} ${active ? "active" : ""}`}
			title={pendingTabTitle(room)}
			onClick={onClick}
		>
			<div className="row-1">
				{failed ? (
					<span className="sk-pending-mark" aria-hidden="true">
						!
					</span>
				) : (
					<span className="sk-pending-spinner" aria-hidden="true" />
				)}
				<span className="name">{room.name}</span>
			</div>
			<div className="row-2">
				<span className="branch">{room.branch}</span>
			</div>
		</div>
	);
};
