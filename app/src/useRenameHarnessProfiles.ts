import { type MutableRefObject, useEffect } from "react";
import type { RoomKey } from "./daemonKeys.ts";
import { onProfilesRenamed } from "./envProfileStore.ts";
import { harnessProfileRenames } from "./envProfiles.ts";
import { patchSequentially } from "./patchSequentially.ts";
import { patchHarness } from "./roomPatch.ts";
import type { Room } from "./types.ts";

// #619: a profile renamed in Settings keeps the harnesses that overrode it.
// #758 batch 3: one daemon patch per harness (archived rooms included, they
// are in the rooms state), one after another because each success bumps the
// room's revision; one refusal does not stop the rest.
export function useRenameHarnessProfiles(roomsRef: MutableRefObject<Room[]>) {
	useEffect(
		() =>
			onProfilesRenamed((renames) => {
				const localRevision = (room: RoomKey) =>
					roomsRef.current.find((r) => r.key === room)?.revision;
				void patchSequentially(
					harnessProfileRenames(roomsRef.current, renames),
					({ room, harness, envProfile }) =>
						patchHarness(room, harness, { envProfile }, { localRevision }),
					(err) => console.warn("[skein] env profile rename patch failed:", err),
				);
			}),
		[roomsRef],
	);
}
