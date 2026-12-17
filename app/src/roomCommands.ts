// The webview's side of the daemon's intent commands (#756, #759): typed
// wrapper over `rooms_execute` (crates/skein-proto/src/room_commands.rs).
//
// A restart is the `restartHarness` intent, never a webview inference: the
// daemon bumps the record's `restartGen`, clears `launch` / `shellClaim` and
// its runner restarts the process once. The new record reaches this client
// through `skein://rooms-changed`, NOT through the command's response (which
// carries revisions only). Every rooms-changed event is applied; the
// `clientId` below is sent because `rooms_execute` takes one and it becomes
// the event's origin, which is informational only.

import { invoke } from "@tauri-apps/api/core";
import {
	type DaemonId,
	type HarnessKey,
	type RoomKey,
	splitHarnessKey,
	splitRoomKey,
} from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import type { RepoIdentity, Room, WireHarness, WireRoom } from "./types.ts";

/** The subset of `RoomCommand` the webview sends. */
export type RoomCommand =
	| { type: "createRoom"; room: WireRoom }
	| { type: "renameRoom"; roomId: string; name: string }
	| { type: "archiveRoom"; roomId: string }
	| { type: "unarchiveRoom"; roomId: string }
	| { type: "reorderRooms"; roomIds: string[] }
	| { type: "deleteRoom"; roomId: string }
	| { type: "setRoomRetired"; roomId: string; retired: boolean }
	| {
			type: "repointRoom";
			roomId: string;
			cwd: string;
			repoRoot?: string;
			repoIdentity?: RepoIdentity;
	  }
	| {
			type: "patchRoom";
			roomId: string;
			expectedRevision: number;
			/** A JSON null value removes the key. */
			fields: Record<string, unknown>;
	  }
	| { type: "addHarness"; roomId: string; harness: WireHarness; activate: boolean }
	| { type: "closeHarness"; roomId: string; harnessId: string }
	| { type: "renameHarness"; roomId: string; harnessId: string; name: string }
	| { type: "setActiveHarness"; roomId: string; harnessId: string }
	| { type: "reorderHarnesses"; roomId: string; harnessIds: string[] }
	| {
			type: "patchHarness";
			roomId: string;
			harnessId: string;
			expectedRevision: number;
			/** A JSON null value removes the key. */
			fields: Record<string, unknown>;
	  }
	| { type: "restartHarness"; roomId: string; harnessId: string }
	| { type: "startShell"; roomId: string; harnessId: string; argv: string[] }
	| {
			type: "setShellClaim";
			roomId: string;
			harnessId: string;
			sessionId: string;
			port?: number;
	  }
	| { type: "releaseShellClaim"; roomId: string; harnessId: string }
	| {
			type: "setHarnessFrontEnd";
			roomId: string;
			harnessId: string;
			frontEnd: "pty" | "structured";
	  };

export interface RefusedCommand {
	index: number;
	reason: string;
}

export interface RoomsExecuteOutcome {
	refused: RefusedCommand[];
	revisions: { roomId: string; revision: number }[];
}

let commandClientId: string | null = null;
/** One id per webview load, sent as the event origin (see above). */
function commandsClientId(): string {
	commandClientId ??= `${crypto.randomUUID()}:commands`;
	return commandClientId;
}

export interface CommandDeps {
	/** One call addresses one daemon (#986); ids inside the commands are bare. */
	execute: (daemon: DaemonId, commands: RoomCommand[]) => Promise<RoomsExecuteOutcome>;
}

export const defaultCommandDeps: CommandDeps = {
	execute: (daemon, commands) =>
		invoke<RoomsExecuteOutcome>("rooms_execute", {
			clientId: commandsClientId(),
			commands,
			daemon,
		}),
};

export const restartCommand = (roomId: string, harnessId: string): RoomCommand => ({
	type: "restartHarness",
	roomId,
	harnessId,
});

/** The restart command of every harness of `room` that runs a PTY. Pure. */
export const restartCommandsFor = (room: Room): RoomCommand[] =>
	room.harnesses
		.filter((h) => HARNESS_KINDS[h.kind].capabilities.pty)
		.map((h) => restartCommand(room.id, h.id));

/** Calls reach the daemon in call order: each starts its execute only
 *  after the previous call settled, success or failure. Callers fire these
 *  without awaiting each other (release a claim, then set one). */
let chain: Promise<unknown> = Promise.resolve();

function runRoomCommands(
	daemon: DaemonId,
	commands: RoomCommand[],
	deps: CommandDeps,
): Promise<RoomsExecuteOutcome> {
	return deps.execute(daemon, commands);
}

/** Like `executeRoomCommands`, but returns the outcome (refusals included)
 *  instead of throwing on a refusal. Same serialisation. An empty
 *  batch sends nothing. */
export function executeRoomCommandsOutcome(
	daemon: DaemonId,
	commands: RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<RoomsExecuteOutcome> {
	if (commands.length === 0) return Promise.resolve({ refused: [], revisions: [] });
	const result = chain.then(() => runRoomCommands(daemon, commands, deps));
	chain = result.catch(() => undefined);
	return result;
}

/** Executes the commands in one batch. Throws when any is refused. Serialised
 *  with every other call (see `chain`); a failed call does not affect later ones. */
export async function executeRoomCommands(
	daemon: DaemonId,
	commands: RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> {
	const outcome = await executeRoomCommandsOutcome(daemon, commands, deps);
	if (outcome.refused.length > 0) {
		const why = outcome.refused.map((r) => `${commands[r.index]?.type ?? "?"}: ${r.reason}`);
		throw new Error(`the daemon refused ${why.join("; ")}`);
	}
}

/** Groups keys by their daemon, in first-seen order: a batch never mixes
 *  daemons, so a caller with keys from several sends one call per daemon. */
export function groupByDaemon<K>(
	keys: readonly K[],
	daemonOf: (key: K) => DaemonId,
): Map<DaemonId, K[]> {
	const groups = new Map<DaemonId, K[]>();
	for (const key of keys) {
		const d = daemonOf(key);
		const g = groups.get(d);
		if (g) g.push(key);
		else groups.set(d, [key]);
	}
	return groups;
}

/** Sends `build(group)` once per daemon the room keys belong to, in order. */
export async function executeForRooms(
	roomKeys: readonly RoomKey[],
	build: (roomIds: string[]) => RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> {
	for (const [daemon, group] of groupByDaemon(roomKeys, (k) => splitRoomKey(k).daemon)) {
		await executeRoomCommands(daemon, build(group.map((k) => splitRoomKey(k).roomId)), deps);
	}
}

/** Restart one harness: exactly one `restartHarness` command. */
export const requestRestart = (
	room: RoomKey,
	harness: HarnessKey,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[restartCommand(roomId, splitHarnessKey(harness).harnessId)],
		deps,
	);
};

/** #758: the post-exit shell. The daemon sets `launch`, clears the claim and
 *  bumps `restartGen`, so the pane remounts when the record comes back. */
export const startShellCommand = (
	roomId: string,
	harnessId: string,
	argv: string[],
): RoomCommand => ({ type: "startShell", roomId, harnessId, argv });

/** Sets the claim and the harness's session id in one daemon write. `port` is
 *  absent from the JSON when undefined. */
export const setShellClaimCommand = (
	roomId: string,
	harnessId: string,
	sessionId: string,
	port?: number,
): RoomCommand => ({
	type: "setShellClaim",
	roomId,
	harnessId,
	sessionId,
	...(port === undefined ? {} : { port }),
});

export const releaseShellClaimCommand = (roomId: string, harnessId: string): RoomCommand => ({
	type: "releaseShellClaim",
	roomId,
	harnessId,
});

export const requestStartShell = (
	room: RoomKey,
	harness: HarnessKey,
	argv: string[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[startShellCommand(roomId, splitHarnessKey(harness).harnessId, argv)],
		deps,
	);
};

export const requestSetShellClaim = (
	room: RoomKey,
	harness: HarnessKey,
	sessionId: string,
	port?: number,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[setShellClaimCommand(roomId, splitHarnessKey(harness).harnessId, sessionId, port)],
		deps,
	);
};

export const requestReleaseShellClaim = (
	room: RoomKey,
	harness: HarnessKey,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => {
	const { daemon, roomId } = splitRoomKey(room);
	return executeRoomCommands(
		daemon,
		[releaseShellClaimCommand(roomId, splitHarnessKey(harness).harnessId)],
		deps,
	);
};
