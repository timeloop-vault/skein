// The main area while a pending room is viewed (#449): what is running, or why
// it failed. `PendingRoomSlot` hides the workspace beneath it without
// unmounting anything, so PTYs and terminals survive.

import type { ReactNode } from "react";
import { useHostUi } from "../hosts/HostUiContext.tsx";
import { isRemoteDaemon } from "../localDaemon.ts";
import { pendingCardText } from "./pendingCardText.ts";
import type { PendingRoom } from "./pendingRooms.ts";
import "../boot.css";
import "./pendingRooms.css";

interface PendingActions {
	onRetry: (id: string) => void;
	onDismiss: (id: string) => void;
}

export const PendingRoomCard = ({
	room,
	onRetry,
	onDismiss,
}: PendingActions & { room: PendingRoom }) => {
	const { hostName } = useHostUi();
	const host = room.daemon && isRemoteDaemon(room.daemon) ? hostName(room.daemon) : null;
	const text = pendingCardText(room, host);
	const failed = room.state === "failed";
	return (
		<div className="sk-boot-error sk-pending">
			<div
				className={`sk-boot-error-card sk-pending-card ${failed ? "failed" : ""}`}
				role={failed ? "alert" : "status"}
			>
				<div className="sk-boot-error-title">{text.heading}</div>
				<div className="sk-pending-status">
					{!failed && <span className="sk-pending-spinner" aria-hidden="true" />}
					{text.status}
				</div>
				{failed && room.error !== undefined && (
					<div className="sk-boot-error-msg sk-pending-error">{room.error}</div>
				)}
				{text.lines.map((line) => (
					<div key={line} className="sk-boot-error-msg">
						{line}
					</div>
				))}
				{text.note && <div className="sk-boot-error-hint">{text.note}</div>}
				{failed && (
					<div className="sk-boot-error-actions">
						{text.canRetry && (
							<button type="button" className="sk-btn primary" onClick={() => onRetry(room.id)}>
								Retry
							</button>
						)}
						<button type="button" className="sk-btn" onClick={() => onDismiss(room.id)}>
							Dismiss
						</button>
					</div>
				)}
			</div>
		</div>
	);
};

export const PendingRoomSlot = ({
	shown,
	onRetry,
	onDismiss,
	children,
}: PendingActions & { shown: PendingRoom | null; children: ReactNode }) => (
	<>
		{/* Always rendered, so showing the card never remounts the workspace. */}
		<div style={{ display: shown ? "none" : "contents" }}>{children}</div>
		{shown && <PendingRoomCard room={shown} onRetry={onRetry} onDismiss={onDismiss} />}
	</>
);
