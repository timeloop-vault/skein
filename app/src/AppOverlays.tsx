// App-level modals/overlays + the toast stack and the two DB-health
// banners (#19), moved out of App.tsx — pure move, no behaviour change.
// Rendered identically from both of App.tsx's `return`s (empty state
// and the normal layout), so this one component covers both.

import { CommandPalette, type PaletteItem } from "./CommandPalette.tsx";
import { ConfirmDialogHost } from "./ConfirmDialog.tsx";
import type { CreationOutcome } from "./creationOutcome.ts";
import type { DaemonId, RoomKey } from "./daemonKeys.ts";
import { NewRoomDialog } from "./NewRoomDialog.tsx";
import type { CreateRoomArgs } from "./NewRoomDialogTypes.ts";
import { Toast, type ToastEntry } from "./notifications.tsx";
import type { DefaultAgents, FolderDefaults, NewRoomMemory } from "./prefs.ts";
import { ReopenRoomModal } from "./ReopenRoomModal.tsx";
import type { SettingsDialogProps } from "./settings/dialogProps.ts";
import { SettingsDialog } from "./settings/SettingsDialog.tsx";
import type { Room } from "./types.ts";
import "./AppOverlays.css";
import "./notifications.css";

export const AppOverlays = ({
	showNewRoom,
	defaultCwd,
	newRoomSeed,
	newRoomDaemon,
	defaultAgents,
	newRoomMemory,
	branchTemplate,
	rememberRoomFolder,
	createRoom,
	setShowNewRoom,
	showPalette,
	paletteItems,
	setShowPalette,
	showSettings,
	settingsProps,
	showReopen,
	archivedRooms,
	allRooms,
	reopenRoom,
	deleteRoomsForever,
	restoreRooms,
	retireRooms,
	unretireRooms,
	setShowReopen,
	toasts,
	jumpToToast,
	dismissToast,
	quarantinedCount,
	setQuarantinedCount,
	backupRoomCount,
	setBackupRoomCount,
}: {
	showNewRoom: boolean;
	defaultCwd: string;
	newRoomDaemon: DaemonId | null;
	newRoomSeed: { cwd: string; defaults: FolderDefaults | undefined; local: boolean };
	defaultAgents: DefaultAgents;
	newRoomMemory: NewRoomMemory;
	branchTemplate: string;
	rememberRoomFolder: (
		folder: string,
		defaults: Omit<FolderDefaults, "lastUsed">,
		daemon: DaemonId | null,
	) => void;
	createRoom: (args: CreateRoomArgs) => Promise<CreationOutcome>;
	setShowNewRoom: (show: boolean) => void;
	showPalette: boolean;
	paletteItems: PaletteItem[];
	setShowPalette: (show: boolean) => void;
	showSettings: boolean;
	settingsProps: SettingsDialogProps;
	showReopen: boolean;
	archivedRooms: Room[];
	// #411: every room, for the "closed by <room>" attribution — see
	// ReopenRoomModal's `allRooms` doc comment.
	allRooms: Room[];
	reopenRoom: (key: RoomKey) => void;
	deleteRoomsForever: (keys: readonly RoomKey[]) => void;
	restoreRooms: (rooms: Room[]) => void;
	retireRooms: (keys: readonly RoomKey[]) => void;
	unretireRooms: (keys: readonly RoomKey[]) => void;
	setShowReopen: (show: boolean) => void;
	toasts: ToastEntry[];
	jumpToToast: (toast: ToastEntry) => void;
	dismissToast: (id: string) => void;
	quarantinedCount: number;
	setQuarantinedCount: (count: number) => void;
	backupRoomCount: number | null;
	setBackupRoomCount: (count: number | null) => void;
}) => {
	return (
		<>
			{showNewRoom && (
				<NewRoomDialog
					// The dialog reads its seed once, at mount. Keyed on it so
					// a folder opened from outside Skein (#255) while the
					// dialog is already up replaces it, not goes unseen.
					key={`${newRoomDaemon ?? ""}|${newRoomSeed.cwd}`}
					defaultCwd={defaultCwd}
					initialCwd={newRoomSeed.cwd}
					initialDaemon={newRoomDaemon}
					initialDefaults={newRoomSeed.defaults}
					defaultAgents={defaultAgents}
					memory={newRoomMemory}
					appBranchTemplate={branchTemplate}
					onRemember={rememberRoomFolder}
					onCommit={(args) =>
						// #991: a folder opened from outside is created on the local daemon.
						createRoom(newRoomSeed.local ? { ...args, fromLocalFolder: true } : args)
					}
					onCancel={() => setShowNewRoom(false)}
				/>
			)}
			{showPalette && <CommandPalette items={paletteItems} onClose={() => setShowPalette(false)} />}
			{showSettings && <SettingsDialog {...settingsProps} />}
			{showReopen && (
				<ReopenRoomModal
					rooms={archivedRooms}
					allRooms={allRooms}
					onReopen={reopenRoom}
					onDelete={deleteRoomsForever}
					onRestore={restoreRooms}
					onRetire={retireRooms}
					onUnretire={unretireRooms}
					onClose={() => setShowReopen(false)}
				/>
			)}
			{/* L5c — toast stack. Floats above everything via `position:
			    fixed`; pointer-events on the container is `none` so it
			    doesn't catch clicks on the underlying app, while each
			    toast re-enables them. */}
			{toasts.length > 0 && (
				<div className="sk-toast-stack">
					{toasts.map((t) => (
						<Toast
							key={t.id}
							toast={t}
							onClick={() => jumpToToast(t)}
							onDismiss={() => dismissToast(t.id)}
						/>
					))}
				</div>
			)}
			{/* #167: some persisted rooms couldn't be parsed and were moved
			    to the quarantine table. Everything else loaded — surface
			    that instead of letting the shrunken room list masquerade
			    as normal. */}
			{quarantinedCount > 0 && (
				<div className="sk-quarantine-banner">
					<span>
						{quarantinedCount === 1
							? "1 saved room couldn't be read and was quarantined"
							: `${quarantinedCount} saved rooms couldn't be read and were quarantined`}
						{" — the rest loaded fine. The raw rows are preserved in skein.db "}
						(sessions_quarantine).
					</span>
					<span
						className="sk-quarantine-banner-x"
						title="Dismiss"
						onClick={() => setQuarantinedCount(0)}
					>
						×
					</span>
				</div>
			)}
			{/* #167: the live rooms table came back empty but the backup
			    next to it still holds rooms — say so instead of rendering
			    first-run onboarding over recoverable data. */}
			{backupRoomCount !== null && (
				<div className="sk-quarantine-banner">
					<span>
						{`Your rooms database is empty, but a backup holding ${backupRoomCount} room${
							backupRoomCount === 1 ? "" : "s"
						} sits next to it as skein.db.bak. To restore: quit Skein, copy skein.db.bak over `}
						skein.db, and delete skein.db-wal / skein.db-shm.
					</span>
					<span
						className="sk-quarantine-banner-x"
						title="Dismiss"
						onClick={() => setBackupRoomCount(null)}
					>
						×
					</span>
				</div>
			)}
			{/* #242: mounted last so it paints above every other overlay
			    above — same z-index (.sk-modal-bg), later DOM sibling wins
			    the paint order. Renders nothing when its queue is empty. */}
			<ConfirmDialogHost />
		</>
	);
};
