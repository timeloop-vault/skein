import type { MutableRefObject } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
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
	return (roomKey: RoomKey, harnessKey: HarnessKey, name: string | undefined) => {
		// #758 batch 3: the daemon writes it (null removes the key); the toast
		// below reads the harness's name, which this write does not change.
		patchHarness(
			roomKey,
			harnessKey,
			{ envProfile: name ?? null },
			{ localRevision: (k) => roomsRef.current.find((r) => r.key === k)?.revision },
		).catch((err: unknown) => {
			console.warn("[skein] env profile patch failed:", err);
		});
		const room = roomsRef.current.find((r) => r.key === roomKey);
		const harness = room?.harnesses.find((h) => h.key === harnessKey);
		if (!room || !harness) return;
		const { names, active, loaded } = envProfileState();
		if (!loaded) return;
		const message = overrideToastMessage(
			harness.name,
			spawnedProfile(harness.key),
			name,
			active,
			names,
		);
		if (message === null) return;
		pushToast({
			id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
			room: room.key,
			harness: harness.key,
			kind: harness.kind,
			roomName: room.name,
			harnessName: harness.name,
			state: "info",
			message,
		});
	};
}
