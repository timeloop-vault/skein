// The one choice between the native folder dialog (a room on this machine)
// and the in-app host picker (a room on another host, #990 D14), shared by
// MissingFolderCard and RepoMismatchCard.

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { type ReactElement, useState } from "react";
import { isRemoteDaemon } from "../localDaemon";
import type { Room } from "../types";
import { HostFolderPicker } from "./HostFolderPicker";

export function useRoomFolderPick(
	room: Pick<Room, "daemon" | "cwd">,
	onPicked: (path: string) => void,
): { pick: () => Promise<void>; picker: ReactElement | null } {
	const [open, setOpen] = useState(false);
	const remote = isRemoteDaemon(room.daemon);

	const pick = async () => {
		if (remote) {
			setOpen(true);
			return;
		}
		const picked = await openDialog({
			directory: true,
			multiple: false,
			title: "Pick a folder for this room",
			...(room.cwd ? { defaultPath: room.cwd } : {}),
		});
		if (typeof picked === "string") onPicked(picked);
	};

	const picker =
		remote && open ? (
			<HostFolderPicker
				daemon={room.daemon}
				{...(room.cwd ? { initialPath: room.cwd } : {})}
				onPick={(path) => {
					setOpen(false);
					onPicked(path);
				}}
				onCancel={() => setOpen(false)}
			/>
		) : null;

	return { pick, picker };
}
