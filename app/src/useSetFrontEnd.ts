import type { MutableRefObject } from "react";
import { setHarnessFrontEnd } from "./structured/api.ts";
import type { Room } from "./types.ts";
import type { useHarnessNotifications } from "./useHarnessNotifications.ts";

type PushToast = ReturnType<typeof useHarnessNotifications>["pushToast"];

// #938: the palette's switch between the terminal and the structured view.
// The daemon may refuse (not a claude harness, ...); that surfaces as an info
// toast, since the palette has no disabled state.
export function useSetFrontEnd(roomsRef: MutableRefObject<Room[]>, pushToast: PushToast) {
	return (roomId: string, harnessId: string, frontEnd: "pty" | "structured") => {
		setHarnessFrontEnd(roomId, harnessId, frontEnd).catch((err: unknown) => {
			const owningRoom = roomsRef.current.find((r) => r.id === roomId);
			const harness = owningRoom?.harnesses.find((h) => h.id === harnessId);
			if (!owningRoom || !harness) return;
			pushToast({
				id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
				roomId,
				harnessId,
				kind: harness.kind,
				roomName: owningRoom.name,
				harnessName: harness.name,
				state: "info",
				message: `Can't switch view: ${err instanceof Error ? err.message : String(err)}`,
			});
		});
	};
}
