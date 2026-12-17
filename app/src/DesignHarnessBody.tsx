// A `design` harness mounted in a room: adapts the room-wide change
// handlers to DesignBody's per-harness props (#433, #528).

import { DesignBody } from "./DesignBody.tsx";
import type { DesignDock } from "./DesignDockButton.tsx";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { type DesignDevice, normalizeDevice } from "./designDevice.ts";
import type { Harness, Room } from "./types.ts";

export type DeviceChangeHandler = (
	room: RoomKey,
	harness: HarnessKey,
	device: DesignDevice | undefined,
) => void;

export type EntryChangeHandler = (room: RoomKey, harness: HarnessKey, entry: string) => void;

interface Props {
	room: Room;
	harness: Harness;
	visible: boolean;
	onEntryChange: EntryChangeHandler;
	onDeviceChange: DeviceChangeHandler;
	dock?: DesignDock;
}

export const DesignHarnessBody = ({
	room,
	harness: h,
	visible,
	onEntryChange,
	onDeviceChange,
	dock,
}: Props) => (
	<DesignBody
		harnessKey={h.key}
		room={room.key}
		cwd={h.cwd ?? room.cwd ?? ""}
		visible={visible}
		entry={h.designEntry}
		onEntryChange={(entry) => onEntryChange(room.key, h.key, entry)}
		device={normalizeDevice(h.designDevice)}
		onDeviceChange={(d) => onDeviceChange(room.key, h.key, d)}
		{...(dock ? { dock } : {})}
	/>
);
