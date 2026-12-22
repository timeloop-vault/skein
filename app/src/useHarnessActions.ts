// Harness/room action helpers, extracted out of App.tsx (#19). Owns
// `switchHarnessInRoom` (the shared active-harness switch: a `setActiveHarness`
// daemon command, no local write), `jumpToHarness` (#65: activate a room AND
// focus a specific harness within it — click-to-jump surfaces), the
// alerted-room/-harness cyclers (#67, `cycleAlertedRoom` /
// `cycleAlertedHarness`, plus the private `topPendingHarness` helper
// they share), `closeHarness` (with its #185 unsaved-files-in-a-Files-
// harness confirm), `restartHarness` (the RestartHarness intent, #759)
// and `startShell` (Enter-for-shell, #752), `addHarness` (#189's + harness picker toggle), and the #241
// inline-rename trio (`startRenameRoom`/`endRenameRoom`/
// `commitRenameRoom`).
// #758 batch 3: `closeHarness` and the two design-field setters are daemon
// commands (closeHarness / patchHarness), with no local write; batch 4:
// `switchHarnessInRoom` sends `setActiveHarness` the same way.
//
// Called from App.tsx right after `useRoomsStore`/`useRoomStripNav`,
// before `useHarnessCreation` — `switchHarnessInRoom` feeds that hook's
// call, and `jumpToHarness` feeds `useHarnessNotifications` just after
// it. None of the functions here actually depend on anything either of
// those hooks returns (they only close over `roomsRef`/`activeRooms`/
// `activeRoomId`/`switchRoom`/`setShowPicker`/`setRenaming`, all
// already available at that point), so there is no real ordering cycle
// — everything below moved into this single hook call rather than
// splitting across two.

import type { Dispatch, MutableRefObject, SetStateAction } from "react";
import { useCallback, useRef } from "react";
import { claudeVersionStore } from "./claudeVersionStore.ts";
import { confirmDialog } from "./confirmDialog.ts";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import type { DesignDevice } from "./designDevice.ts";
import { filesRegistry } from "./filesRegistry.ts";
import { harnessActivity, TRANSITION_SOURCE } from "./harnessActivity.ts";
import { harnessInput } from "./harnessInput.ts";
import type { GateResult } from "./harnessInputGate.ts";
import {
	requestCloseHarness,
	requestRenameHarness,
	switchActiveHarness,
} from "./harnessLifecycleCommands.ts";
import { canRestart } from "./harnessRestart.ts";
import { type HostPresenceOf, isOfflineRoomKey } from "./hosts/offlineRoom.ts";
import { mailHold } from "./mailHold.ts";
import { type RestartSource, sendPhaseInput } from "./phaseInput.ts";
import { type ShellStartResult, startPostExitShell } from "./postExitShell.ts";
import type { RenameTarget } from "./RoomStrip.tsx";
import { forgetReported } from "./reportedSessions.ts";
import { requestedActive } from "./requestedActiveHarness.ts";
import { requestRestart } from "./roomCommands.ts";
import { type ActiveRoomKey, activeHarnessKeyOf } from "./roomKeys.ts";
import { requestRenameRoom } from "./roomLifecycleCommands.ts";
import { patchHarness } from "./roomPatch.ts";
import { stillExists } from "./roomsStoreProbe.ts";
import { pickerAfterHarnessSelect } from "./tempView.ts";
import type { Room } from "./types.ts";
import { writePending } from "./viewFieldWrites.ts";

/// #490: harness keys with a restart currently awaiting.
const restartsInFlight = new Set<HarnessKey>();

export function useHarnessActions(
	switchRoom: (key: RoomKey) => void,
	activeRoomId: ActiveRoomKey,
	activeRooms: Room[],
	setShowPicker: Dispatch<SetStateAction<RoomKey | null>>,
	setRenaming: Dispatch<SetStateAction<RenameTarget | null>>,
	roomsRef: MutableRefObject<Room[]>,
	hostPresenceOf: HostPresenceOf,
) {
	// biome-ignore lint/correctness/useExhaustiveDependencies: setRenaming is a plain useState setter passed in from App.tsx (#19) — stable across renders like any local useState, but biome can't prove that through a function parameter.
	const startRenameRoom = useCallback(
		(key: RoomKey, host: "group" | "tab" = "tab") => setRenaming({ key, host }),
		[],
	);
	// biome-ignore lint/correctness/useExhaustiveDependencies: setRenaming is a plain useState setter passed in from App.tsx (#19) — stable across renders like any local useState, but biome can't prove that through a function parameter.
	const endRenameRoom = useCallback(() => setRenaming(null), []);
	// #758 batch 2: the daemon renames; the name follows rooms-changed.
	// #989: a room of a host that is not connected is not renamed.
	const hostPresenceOfRef = useRef(hostPresenceOf);
	hostPresenceOfRef.current = hostPresenceOf;
	const commitRenameRoom = useCallback((room: RoomKey, name: string) => {
		if (isOfflineRoomKey(room, hostPresenceOfRef.current)) return;
		requestRenameRoom(room, name).catch((err) => {
			console.warn("[skein] rename room refused:", err);
		});
	}, []);

	// #758 batch 4: a daemon command, no local write; the active harness
	// follows rooms-changed. A closed harness is refused by the daemon.
	// The requested harness is remembered until the event shows it (see
	// requestedActiveHarness.ts); a refusal ends that, and the user is then
	// really looking at the room's old harness, so its badge clears now: the
	// on-view effect's deps do not change by themselves.
	const activeRoomIdLive = useRef(activeRoomId);
	activeRoomIdLive.current = activeRoomId;
	const switchHarnessInRoom = (room: RoomKey, harness: HarnessKey) => {
		void switchActiveHarness(roomsRef.current, room, harness, undefined, {
			onRefused: (rk) => {
				if (rk !== activeRoomIdLive.current) return;
				const r = roomsRef.current.find((x) => x.key === rk);
				// `activeHarnessId` is the daemon's bare id: key it with the room's daemon.
				const shown = r ? activeHarnessKeyOf(r) : null;
				if (shown) void writePending(roomsRef, shown, 0, rk);
			},
		});
	};

	// #561: a USER picking a harness tab; also dismisses that room's open
	// "+ harness" picker. Programmatic callers use `switchHarnessInRoom`.
	const selectHarness = (room: RoomKey, harness: HarnessKey) => {
		switchHarnessInRoom(room, harness);
		setShowPicker((cur) => pickerAfterHarnessSelect(cur, room));
	};

	// Jump to a specific harness: activate its room AND focus it within
	// that room. Every click-to-jump surface (toast, status-bar urgent
	// indicator, future inbox) should land on the harness that wanted
	// attention, not just its room (#65).
	const jumpToHarness = (room: RoomKey, harness: HarnessKey) => {
		switchRoom(room);
		selectHarness(room, harness);
	};

	// #67: the same "highest-pending harness, ties broken by harness
	// order" picker the urgent indicator uses (#65).
	const topPendingHarness = (room: Room) =>
		[...room.harnesses]
			.filter((h) => (h.pendingNotifications ?? 0) > 0)
			.sort((a, b) => (b.pendingNotifications ?? 0) - (a.pendingNotifications ?? 0))[0] ??
		room.harnesses[0];

	// #67: step to the next/previous room that has any pending
	// notifications, landing on its most-pending harness. Wraps; no-op if
	// nothing is pending. If the current room isn't alerted, a forward
	// step starts at the first alerted room (backward at the last).
	const cycleAlertedRoom = (delta: number) => {
		const alerted = activeRooms.filter(
			(r) => r.harnesses.reduce((a, h) => a + (h.pendingNotifications ?? 0), 0) > 0,
		);
		if (alerted.length === 0) return;
		const idx = alerted.findIndex((r) => r.key === activeRoomId);
		const nextIdx =
			idx === -1
				? delta > 0
					? 0
					: alerted.length - 1
				: (idx + delta + alerted.length) % alerted.length;
		const next = alerted[nextIdx];
		if (!next) return;
		const winner = topPendingHarness(next);
		if (winner) jumpToHarness(next.key, winner.key);
		else switchRoom(next.key);
	};

	// #67: step across every alerted harness (room order × harness order),
	// visiting each once before wrapping. Lands on the exact harness.
	const cycleAlertedHarness = (delta: number) => {
		const tuples: Array<{ room: RoomKey; harness: HarnessKey }> = [];
		for (const r of activeRooms) {
			for (const h of r.harnesses) {
				if ((h.pendingNotifications ?? 0) > 0) tuples.push({ room: r.key, harness: h.key });
			}
		}
		if (tuples.length === 0) return;
		const curRoom = activeRooms.find((r) => r.key === activeRoomId);
		const curActive = curRoom ? requestedActive.effectiveActive(curRoom, Date.now()) : undefined;
		const idx = tuples.findIndex((t) => t.room === activeRoomId && t.harness === curActive);
		const nextIdx =
			idx === -1
				? delta > 0
					? 0
					: tuples.length - 1
				: (idx + delta + tuples.length) % tuples.length;
		const next = tuples[nextIdx];
		if (next) jumpToHarness(next.room, next.harness);
	};

	const closeHarness = (roomKey: RoomKey, harness: HarnessKey) => {
		// The daemon's CloseHarness does not refuse a room's last harness, so
		// the guard stays here, read from live state before sending.
		const room = roomsRef.current.find((r) => r.key === roomKey);
		if (!room || room.harnesses.length <= 1) return;
		const proceed = () => {
			// #758 batch 3: the daemon closes it; the record leaves state on
			// rooms-changed. Local forgets only once it succeeded.
			requestCloseHarness(roomKey, harness)
				.then(() => {
					claudeVersionStore.forget(harness);
					forgetReported(harness);
				})
				.catch((err: unknown) => {
					console.warn("[skein] close harness refused:", err);
				});
		};
		// #185: a files harness may hold unsaved buffers (memory-only).
		// #242: in-app confirm, not plugin-dialog's native one.
		const dirty = filesRegistry.dirtyNames(harness);
		if (dirty.length > 0) {
			void confirmDialog({
				title: "Unsaved changes",
				message: `${dirty.length} unsaved file${dirty.length === 1 ? "" : "s"} (${dirty.join(", ")}) will be discarded. Close anyway?`,
				confirmLabel: "Close anyway",
				cancelLabel: "Cancel",
				kind: "warning",
			})
				.then((ok) => {
					if (ok) proceed();
				})
				.catch((err: unknown) => {
					console.error("[skein] confirmDialog failed:", err);
				});
			return;
		}
		proceed();
	};

	// #752: Enter on an exited pane records the post-exit shell as the
	// harness's launch mode; the tool's `cmd` stays on the record.
	const startShell = async (room: RoomKey, harness: HarnessKey): Promise<ShellStartResult> => {
		// #758: the daemon's `startShell` sets launch, clears the claim and bumps
		// restartGen, so the pane remounts on the rooms-changed echo. No local write.
		const result = await startPostExitShell(room, harness, () => {
			const h = findHarness(room, harness);
			return h ? (h.restartGen ?? 0) : null;
		});
		if (result.status === "failed") console.warn("[skein] start_shell failed:", result.reason);
		return result;
	};

	// #490: restart a harness in place — kill its process and respawn from
	// its own record (resume form). Callable from code (#491); refuses with
	// a reason, doing nothing, unless `canRestart` passes against LIVE state
	// read now, not render-time props. The gate is evaluated twice: up
	// front, and again after the async port/probe work, because a turn or
	// keystroke can land while awaiting.
	const restartHarness = async (
		room: RoomKey,
		harness: HarnessKey,
		source: RestartSource = TRANSITION_SOURCE.UserRestart,
	): Promise<GateResult> => {
		// One restart per harness at a time: the awaits below leave a window
		// where a second call would pass the same gates and respawn twice.
		if (restartsInFlight.has(harness)) {
			return { ok: false, reason: "a restart is already in progress" };
		}
		restartsInFlight.add(harness);
		try {
			return await doRestart(room, harness, source);
		} finally {
			restartsInFlight.delete(harness);
		}
	};

	const localRevision = (room: RoomKey) => roomsRef.current.find((r) => r.key === room)?.revision;

	const findHarness = (room: RoomKey, harness: HarnessKey) =>
		roomsRef.current.find((r) => r.key === room)?.harnesses.find((x) => x.key === harness);

	const doRestart = async (
		room: RoomKey,
		harness: HarnessKey,
		source: RestartSource,
	): Promise<GateResult> => {
		const h = findHarness(room, harness);
		if (!h) return { ok: false, reason: "that harness no longer exists" };
		const gate = (): GateResult =>
			canRestart({
				kind: h.kind,
				capabilities: HARNESS_KINDS[h.kind].capabilities,
				phase: harnessActivity.get(h.key)?.phase ?? null,
				mailHeld: mailHold.get(h.key).held,
				draft: harnessInput.draft(h.key),
			});
		const first = gate();
		if (!first.ok) return first;
		// opencode with no (or a vanished) session refuses: its `--continue`
		// would pick the most recent conversation in the cwd, which
		// harnesses in a room share, so it could attach a sibling's.
		// Claude never refuses for session reasons: with no id, or a
		// transcript that's gone (the boot path's rule, useRoomsHydrate),
		// the daemon mints a fresh session instead.
		const gone = !h.sessionId || !(await stillExists(h));
		if (gone && h.kind === "opencode") {
			return { ok: false, reason: "no conversation to resume yet" };
		}
		// A turn or keystroke may have landed during the await.
		const second = gate();
		if (!second.ok) return second;
		if (!findHarness(room, harness)) {
			return { ok: false, reason: "that harness no longer exists" };
		}
		// Before the command: the daemon's row reads the harness's phase now
		// (`from`, has-user-input), and once it has respawned that is the new
		// process's. If the command then fails, one stray "spawning" row is
		// logged; the machine itself is untouched by this input.
		sendPhaseInput(h.key, { kind: "restartRequested", source });
		// #759: the restart is the daemon's. It bumps the record's restartGen,
		// clears launch/shellClaim and restarts the process once; the spawn
		// derives the argv from the record and probes the session itself (a
		// vanished Claude transcript starts fresh), so no cmd is written here.
		try {
			await requestRestart(room, harness);
		} catch (err) {
			console.warn("[skein] restart_harness failed:", err);
			return { ok: false, reason: "couldn't restart the harness" };
		}
		return { ok: true };
	};

	// #758 batch 3: the daemon renames; the tab follows rooms-changed. An
	// unchanged name is a daemon no-op.
	const renameHarness = (room: RoomKey, harness: HarnessKey, name: string) => {
		requestRenameHarness(room, harness, name).catch((err: unknown) => {
			console.warn("[skein] rename harness refused:", err);
		});
	};

	// #433: a design harness's chosen preview entry. Persisted with the
	// rooms blob; there is no process to respawn.
	const setHarnessDesignEntry = (room: RoomKey, harness: HarnessKey, entry: string) => {
		patchHarness(room, harness, { designEntry: entry }, { localRevision }).catch((err: unknown) => {
			console.warn("[skein] design entry patch failed:", err);
		});
	};

	// #528: the design pane's device setting. undefined removes the key.
	const setHarnessDesignDevice = (
		room: RoomKey,
		harness: HarnessKey,
		device: DesignDevice | undefined,
	) => {
		patchHarness(room, harness, { designDevice: device ?? null }, { localRevision }).catch(
			(err: unknown) => {
				console.warn("[skein] design device patch failed:", err);
			},
		);
	};

	// #189: clicking + harness again toggles the picker closed.
	// #989: a stub room of a host that is not connected has no daemon to add to.
	const addHarness = (room: RoomKey) => {
		if (isOfflineRoomKey(room, hostPresenceOfRef.current)) return;
		setShowPicker((cur) => (cur === room ? null : room));
	};

	return {
		startRenameRoom,
		endRenameRoom,
		commitRenameRoom,
		switchHarnessInRoom,
		selectHarness,
		jumpToHarness,
		cycleAlertedRoom,
		cycleAlertedHarness,
		closeHarness,
		startShell,
		restartHarness,
		renameHarness,
		setHarnessDesignEntry,
		setHarnessDesignDevice,
		addHarness,
	};
}
