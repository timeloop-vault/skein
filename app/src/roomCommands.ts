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
import type { Room } from "./types.ts";

/** The subset of `RoomCommand` the webview sends. */
export type RoomCommand =
	| { type: "restartHarness"; roomId: string; harnessId: string }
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

/** Drains the pending room sync (so the daemon acts on current records), then
 *  executes the commands in one batch. Throws when any is refused. */
export async function executeRoomCommands(
	commands: RoomCommand[],
	deps: CommandDeps = defaultCommandDeps,
): Promise<void> {
	if (commands.length === 0) return;
	await deps.drain();
	const outcome = await deps.execute(commands);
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
