import type { ComponentProps } from "react";
import type { RoomKey } from "./daemonKeys.ts";
import { PendingRoomTab } from "./pendingRooms/PendingRoomTab.tsx";
import type { PendingRoom } from "./pendingRooms/pendingRooms.ts";
import { GroupRow, type RenameTarget, RoomStrip } from "./RoomStrip.tsx";
import type { StripSegment } from "./roomGroups.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import { hints } from "./shortcuts.ts";
import { shownActiveId } from "./tempView.ts";
import "./RoomStrip.css";

type StripProps = ComponentProps<typeof RoomStrip>;

// The two-level room strip: the top row (one tab per segment, plus the
// `+` button) and, when the active room is IN a group, the second row.
export const RoomTabStrip = ({
	stripSegments,
	activeSegment,
	activeRoomId,
	onSelectSegment,
	closeRoom,
	openNewRoom,
	openNewRoomAt,
	openGroupPlaceholder,
	switchRoom,
	dragWiring,
	renaming,
	onStartRename,
	onRename,
	onRenameEnd,
	controlCenterOpen,
	onToggleControlCenter,
	pending,
}: {
	stripSegments: StripSegment[];
	activeSegment: StripSegment | undefined;
	activeRoomId: ActiveRoomKey;
	onSelectSegment: StripProps["onSelectSegment"];
	closeRoom: (key: RoomKey) => Promise<void> | void;
	openNewRoom: () => Promise<void> | void;
	openNewRoomAt: ComponentProps<typeof GroupRow>["onNewRoom"];
	openGroupPlaceholder: ComponentProps<typeof GroupRow>["onOpenPlaceholder"];
	switchRoom: (key: RoomKey) => void;
	dragWiring: StripProps["dragWiring"];
	renaming: RenameTarget | null;
	onStartRename: StripProps["onStartRename"];
	onRename: (key: RoomKey, name: string) => void;
	onRenameEnd: StripProps["onRenameEnd"];
	controlCenterOpen: boolean;
	onToggleControlCenter: () => void;
	/** #449: placeholder tabs, and the one whose card is in the main area. */
	pending: { rooms: readonly PendingRoom[]; shownId: string | null; view: (id: string) => void };
}) => {
	// #560, #449: no room tab reads as active while something else owns the area.
	const shown = shownActiveId(
		activeRoomId === "" ? null : activeRoomId,
		controlCenterOpen || pending.shownId !== null,
	);
	return (
		<>
			{/* #271: data-drag-strip lets useTabDrag's hitTest resolve a drop
		    over blank strip space or the `+` button to an end-of-strip
		    gap, instead of finding nothing draggable there. */}
			<div className="sk-tabstrip" data-drag-strip="room">
				<RoomStrip
					segments={stripSegments}
					activeRoomId={shown}
					onSelectSegment={onSelectSegment}
					onCloseRoom={(key) => void closeRoom(key)}
					dragWiring={dragWiring}
					renaming={renaming}
					onStartRename={onStartRename}
					onRename={onRename}
					onRenameEnd={onRenameEnd}
				/>
				{pending.rooms.map((r) => (
					<PendingRoomTab
						key={r.id}
						room={r}
						active={!controlCenterOpen && r.id === pending.shownId}
						onClick={() => {
							// The card sits under the Control Center.
							if (controlCenterOpen) onToggleControlCenter();
							pending.view(r.id);
						}}
					/>
				))}
				<div className="sk-tab-newbtn" onClick={() => void openNewRoom()} title="New room">
					+
				</div>
				<button
					type="button"
					className="sk-tab-newbtn sk-tab-ccbtn"
					aria-pressed={controlCenterOpen}
					title={`Control Center (${hints.controlCenter})`}
					onClick={onToggleControlCenter}
				>
					▦
				</button>
			</div>
			{/* #76: the second row — the active group's own rooms, main
		    pinned first — only when the active room is IN a group. A
		    repository with a single open room stays a plain top-level
		    tab and never grows this row. #449: nor under a placeholder, where
			    it would describe the hidden room. */}
			{activeSegment?.kind === "group" && pending.shownId === null && (
				<GroupRow
					seg={activeSegment}
					activeRoomId={shown}
					onSwitchRoom={switchRoom}
					onCloseRoom={(key) => void closeRoom(key)}
					onOpenPlaceholder={openGroupPlaceholder}
					onNewRoom={openNewRoomAt}
					dragWiring={dragWiring}
					renaming={renaming}
					onStartRename={onStartRename}
					onRename={onRename}
					onRenameEnd={onRenameEnd}
				/>
			)}
		</>
	);
};
