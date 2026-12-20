// Missing-folder recovery + repo-identity half of useRoomsStore (#459
// split of #19): #164 recreate/repoint, #418 "same repo" / retire.
// #842: the gates themselves are the daemon's verdict (`Room.gate`); these
// actions only send the user's choice and never touch a local gate state.
// State and refs are owned by useRoomsStore and passed in.

import { invoke } from "@tauri-apps/api/core";
import { type Dispatch, type MutableRefObject, type SetStateAction, useCallback } from "react";
import { reportActionFailure } from "./argvFailure.ts";
import { harnessKey, type RoomKey } from "./daemonKeys.ts";
import { reportHarnessSession } from "./harnessSessionReport.ts";
import { type HostPresenceOf, isOfflineRoomKey } from "./hosts/offlineRoom.ts";
import { sessionsToClearOnRepoint } from "./missingFolder.ts";
import type { FolderInfoDto } from "./NewRoomDialog.tsx";
import type { RenameTarget } from "./RoomStrip.tsx";
import { executeRoomCommands } from "./roomCommands.ts";
import {
	confirmRefusalNotice,
	recheckGate,
	confirmSameRepo as sendConfirmSameRepo,
} from "./roomGate.ts";
import { type LastUsedByGroup, nextActiveAfterClose } from "./roomGroups.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import { repointCommands, requestArchiveAndRetireRoom } from "./roomLifecycleCommands.ts";
import type { Room } from "./types.ts";

export interface RoomsRepoIdentityDeps {
	activeRooms: Room[];
	roomsRef: MutableRefObject<Room[]>;
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>;
	lastUsedByGroupRef: MutableRefObject<LastUsedByGroup>;
	setActiveRoomId: Dispatch<SetStateAction<ActiveRoomKey>>;
	setRenaming: Dispatch<SetStateAction<RenameTarget | null>>;
	hostPresenceOf: HostPresenceOf;
}

export function useRoomsRepoIdentity(d: RoomsRepoIdentityDeps) {
	const {
		activeRooms,
		roomsRef,
		activeRoomIdRef,
		lastUsedByGroupRef,
		setActiveRoomId,
		setRenaming,
		hostPresenceOf,
	} = d;

	// #164: "Recreate worktree" on a MissingFolderCard. Only ever called
	// when `recoveryOptions` offered it (room.branch/repoRoot set, cwd a
	// worktree, branch still in the repo) — `git_restore_worktree`
	// re-attaches that branch at the room's existing `cwd`, so no argv
	// or sessionId needs rebuilding: the folder just reappears where
	// every harness already expects it.
	const recreateMissingWorktree = useCallback(
		async (room: Room): Promise<{ ok: true } | { ok: false; error: string }> => {
			if (!room.repoRoot || !room.branch || !room.cwd) {
				return { ok: false, error: "This room is missing a branch or repository record." };
			}
			try {
				await invoke("git_restore_worktree", {
					daemon: room.daemon,
					repoPath: room.repoRoot,
					branch: room.branch,
					worktreePath: room.cwd,
				});
				// The folder is back: have the daemon re-judge it, so the card
				// goes when the new verdict arrives (never lifted locally).
				void recheckGate(room.key).catch((err: unknown) =>
					console.warn(`[skein] gate recheck failed for room ${room.id}:`, err),
				);
				return { ok: true };
			} catch (err) {
				return { ok: false, error: err instanceof Error ? err.message : String(err) };
			}
		},
		[],
	);

	// #164: "Pick another folder" on a MissingFolderCard. Unlike the
	// worktree recreate above, the room's `cwd` itself changes, so every
	// harness that resumed into the old folder needs `repointRoom`'s
	// full treatment (session cleared through the daemon, #755; fresh argv).
	const pickMissingFolder = useCallback(async (room: Room, newCwd: string) => {
		// The picked folder may belong to a different repo (or none at
		// all). An absent `repoRoot` clears the stored one, so send the
		// folder's own root: a repo gets its root, a plain folder gets no
		// group, and a failed invoke keeps the room's old repoRoot. Whether
		// it is the room's repo is the daemon's call (`Room.gate`).
		let nextRepoRoot = room.repoRoot;
		try {
			const info = await invoke<FolderInfoDto>("git_inspect_folder", {
				daemon: room.daemon,
				path: newCwd,
			});
			nextRepoRoot = info.isRepo ? info.root : undefined;
		} catch (err) {
			console.warn(`[skein] git_inspect_folder repoint check failed for room ${room.id}:`, err);
		}
		// #755: the old folder's conversation id is the daemon's to drop;
		// the spawn cannot rediscover that for opencode/Hermes. Await each
		// BEFORE the repoint that respawns. A failed report is logged and
		// skipped (the spawn's session probe is the fallback).
		await Promise.all(
			sessionsToClearOnRepoint(room).map(async (harnessId) => {
				try {
					await reportHarnessSession(room.key, harnessKey(room.daemon, harnessId), {
						mode: "clear",
					});
				} catch (err) {
					console.warn(
						`[skein] harness_session_report clear failed for harness ${harnessId}:`,
						err,
					);
				}
			}),
		);
		// #758: one batch. The daemon moves the room and its harnesses (and
		// returns shell-mode ones to their tool); a PTY harness restarts; the
		// daemon starts nothing in a gated folder.
		try {
			await executeRoomCommands(
				room.daemon,
				repointCommands(
					room,
					{ cwd: newCwd, ...(nextRepoRoot ? { repoRoot: nextRepoRoot } : {}) },
					true,
				),
			);
		} catch (err) {
			// Nothing changed: the card stays as the daemon last judged it.
			console.warn(`[skein] repoint failed for room ${room.id}:`, err);
		}
	}, []);

	// #418: the user says the folder's repo IS the room's (a re-clone, a
	// history rewrite). The daemon stores the folder's identity and lifts the
	// gate (the card goes when `room.gate` clears), or refuses; nothing is
	// lifted here.
	const confirmSameRepo = async (key: RoomKey) => {
		try {
			await sendConfirmSameRepo(key);
		} catch (err) {
			console.warn(`[skein] confirming the same repo failed for room ${key}:`, err);
			const why = confirmRefusalNotice(err);
			if (why === null) return;
			reportActionFailure(
				"confirm this is the same repo",
				why,
				roomsRef.current.find((r) => r.key === key),
			);
		}
	};

	// #418: the folder holds another repo and the room's history is
	// what is left worth keeping: archive + retire (#417) without the
	// close confirm, moving focus as closeRoom does.
	const retireMismatchedRoom = async (key: RoomKey) => {
		// #989: no daemon to ask for a room of a host that is not connected.
		if (isOfflineRoomKey(key, hostPresenceOf)) return;
		try {
			await requestArchiveAndRetireRoom(key);
		} catch (err) {
			console.warn(`[skein] archive and retire failed for room ${key}:`, err);
			return;
		}
		if (key === activeRoomIdRef.current) {
			const nextActive = nextActiveAfterClose(activeRooms, key, lastUsedByGroupRef.current);
			setActiveRoomId(nextActive?.key ?? "");
		}
		setRenaming((cur) => (cur?.key === key ? null : cur));
	};

	return { recreateMissingWorktree, pickMissingFolder, confirmSameRepo, retireMismatchedRoom };
}
