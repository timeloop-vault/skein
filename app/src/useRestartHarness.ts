import type { MutableRefObject } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import type { GateResult } from "./harnessInputGate.ts";
import type { Room } from "./types.ts";
import type { useHarnessNotifications } from "./useHarnessNotifications.ts";

type PushToast = ReturnType<typeof useHarnessNotifications>["pushToast"];

// #490: palette entry point — a refusal (the gate re-checks live) surfaces
// as an info toast, since the palette has no disabled state.
export function useRestartHarness(
	roomsRef: MutableRefObject<Room[]>,
	restartHarness: (room: RoomKey, harness: HarnessKey) => Promise<GateResult>,
	pushToast: PushToast,
) {
	return (room: RoomKey, harnessKey: HarnessKey) => {
		void restartHarness(room, harnessKey).then((result) => {
			if (result.ok) return;
			const owningRoom = roomsRef.current.find((r) => r.key === room);
			const harness = owningRoom?.harnesses.find((h) => h.key === harnessKey);
			if (!owningRoom || !harness) return;
			pushToast({
				id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
				room: owningRoom.key,
				harness: harness.key,
				kind: harness.kind,
				roomName: owningRoom.name,
				harnessName: harness.name,
				state: "info",
				message: `Can't restart: ${result.reason}`,
			});
		});
	};
}
