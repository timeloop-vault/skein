import type { MutableRefObject } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { setHarnessFrontEnd } from "./structured/api.ts";
import type { Room } from "./types.ts";
import type { useHarnessNotifications } from "./useHarnessNotifications.ts";

type PushToast = ReturnType<typeof useHarnessNotifications>["pushToast"];

// #938: the palette's switch between the terminal and the structured view.
// The daemon may refuse (not a claude harness, ...); that surfaces as an info
// toast, since the palette has no disabled state.
export function useSetFrontEnd(roomsRef: MutableRefObject<Room[]>, pushToast: PushToast) {
	return (room: RoomKey, harness: HarnessKey, frontEnd: "pty" | "structured") => {
		setHarnessFrontEnd(room, harness, frontEnd).catch((err: unknown) => {
			const owningRoom = roomsRef.current.find((r) => r.key === room);
			const owningHarness = owningRoom?.harnesses.find((h) => h.key === harness);
			if (!owningRoom || !owningHarness) return;
			pushToast({
				id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
				room: owningRoom.key,
				harness: owningHarness.key,
				kind: owningHarness.kind,
				roomName: owningRoom.name,
				harnessName: owningHarness.name,
				state: "info",
				message: `Can't switch view: ${err instanceof Error ? err.message : String(err)}`,
			});
		});
	};
}
