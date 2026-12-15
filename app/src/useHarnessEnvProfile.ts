import type { MutableRefObject } from "react";
import { overrideToastMessage } from "./envProfileMenu.ts";
import { envProfileState } from "./envProfileStore.ts";
import { patchHarness } from "./roomPatch.ts";
import { spawnedProfile } from "./spawnedEnvProfile.ts";
import type { Room } from "./types.ts";
import type { useHarnessNotifications } from "./useHarnessNotifications.ts";

type PushToast = ReturnType<typeof useHarnessNotifications>["pushToast"];

// #615: the Actions menu's per-harness env profile. Persisted with the rooms
// blob and read at spawn time only, so nothing restarts — a running
// harness keeps its env until restarted, and the toast says so. `undefined`
// removes the key (follow the global profile).
export function useHarnessEnvProfile(roomsRef: MutableRefObject<Room[]>, pushToast: PushToast) {
	return (roomId: string, harnessId: string, name: string | undefined) => {
		// #758 batch 3: the daemon writes it (null removes the key); the toast
		// below reads the harness's name, which this write does not change.
		patchHarness(
			roomId,
			harnessId,
			{ envProfile: name ?? null },
			{ localRevision: (id) => roomsRef.current.find((r) => r.id === id)?.revision },
		).catch((err: unknown) => {
			console.warn("[skein] env profile patch failed:", err);
		});
		const room = roomsRef.current.find((r) => r.id === roomId);
		const harness = room?.harnesses.find((h) => h.id === harnessId);
		if (!room || !harness) return;
		const { names, active, loaded } = envProfileState();
		if (!loaded) return;
		const message = overrideToastMessage(
			harness.name,
			spawnedProfile(harnessId),
			name,
			active,
			names,
		);
		if (message === null) return;
		pushToast({
			id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
			roomId,
			harnessId,
			kind: harness.kind,
			roomName: room.name,
			harnessName: harness.name,
			state: "info",
			message,
		});
	};
}
