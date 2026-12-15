// The webview's side of the daemon's intent commands (#756, #759): typed
// wrapper over `rooms_execute` (crates/skein-proto/src/room_commands.rs).
//
// A restart is the `restartHarness` intent, never a webview inference: the
// daemon bumps the record's `restartGen`, clears `launch` / `shellClaim` and
// its runner restarts the process once. The new record reaches this client
// through `skein://rooms-changed`, NOT through the command's response (which
// carries revisions only). Hence the separate client id below: the sync
// controller drops events whose origin is its own `clientId` (the echo of its
// own `rooms_apply`), so the command path must not share it, or the new
// `restartGen` and the cleared launch would never reach the rooms state.
// The event is applied as a foreign change (rebase: the daemon's value wins
// for the daemon-owned keys; launch/shellClaim equal the baseline once the
// pending sync is drained, so the remote, cleared, value is taken).

import { invoke } from "@tauri-apps/api/core";
import { HARNESS_KINDS } from "./data.tsx";
import { drainRoomsBounded } from "./roomsFlush.ts";
import type { Harness, RepoIdentity, Room } from "./types.ts";

/** The subset of `RoomCommand` the webview sends. */
export type RoomCommand =
	| { type: "createRoom"; room: Room }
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
	| { type: "addHarness"; roomId: string; harness: Harness; activate: boolean }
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
/** One id per webview load, distinct from the rooms sync's own (see above). */
function commandsClientId(): string {
	commandClientId ??= `${crypto.randomUUID()}:commands`;
	return commandClientId;
}

export interface CommandDeps {
	/** Wait until the client's pending room mutations are at the daemon. */
	drain: () => Promise<void>;
	execute: (commands: RoomCommand[]) => Promise<RoomsExecuteOutcome>;
}

export const defaultCommandDeps: CommandDeps = {
	drain: () => drainRoomsBounded(),
	execute: (commands) =>
		invoke<RoomsExecuteOutcome>("rooms_execute", { clientId: commandsClientId(), commands }),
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

/** Calls reach the daemon in call order: each starts its drain + execute only
 *  after the previous call settled, success or failure. Callers fire these
 *  without awaiting each other (release a claim, then set one). */
let chain: Promise<unknown> = Promise.resolve();

async function runRoomCommands(
	commands: RoomCommand[],
	deps: CommandDeps,
): Promise<RoomsExecuteOutcome> {
	await deps.drain();
	return deps.execute(commands);
}

/** Like `executeRoomCommands`, but returns the outcome (refusals included)
 *  instead of throwing on a refusal. Same drain, same serialisation. An empty
 *  batch sends nothing. */
export function executeRoomCommandsOutcome(
	commands: RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<RoomsExecuteOutcome> {
	if (commands.length === 0) return Promise.resolve({ refused: [], revisions: [] });
	const result = chain.then(() => runRoomCommands(commands, deps));
	chain = result.catch(() => undefined);
	return result;
}

/** Drains the pending room sync (so the daemon acts on current records), then
 *  executes the commands in one batch. Throws when any is refused. Serialised
 *  with every other call (see `chain`); a failed call does not affect later ones. */
export async function executeRoomCommands(
	commands: RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> {
	const outcome = await executeRoomCommandsOutcome(commands, deps);
	if (outcome.refused.length > 0) {
		const why = outcome.refused.map((r) => `${commands[r.index]?.type ?? "?"}: ${r.reason}`);
		throw new Error(`the daemon refused ${why.join("; ")}`);
	}
}

/** Restart one harness: exactly one `restartHarness` command. */
export const requestRestart = (
	roomId: string,
	harnessId: string,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => executeRoomCommands([restartCommand(roomId, harnessId)], deps);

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
	roomId: string,
	harnessId: string,
	argv: string[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => executeRoomCommands([startShellCommand(roomId, harnessId, argv)], deps);

export const requestSetShellClaim = (
	roomId: string,
	harnessId: string,
	sessionId: string,
	port?: number,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> =>
	executeRoomCommands([setShellClaimCommand(roomId, harnessId, sessionId, port)], deps);

export const requestReleaseShellClaim = (
	roomId: string,
	harnessId: string,
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> => executeRoomCommands([releaseShellClaimCommand(roomId, harnessId)], deps);
