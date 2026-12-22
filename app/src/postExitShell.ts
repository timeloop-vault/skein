// Enter on an exited harness (#752). The shell is the one of the host whose
// daemon runs the room (#1027), so it is asked there on every press: no cache,
// so a changed shell setting applies at once.

import { invoke } from "@tauri-apps/api/core";
import { type DaemonId, type HarnessKey, type RoomKey, splitRoomKey } from "./daemonKeys.ts";
import { requestStartShell } from "./roomCommands.ts";

export type ShellStartResult =
	| { status: "started" }
	/** Nothing was sent and there is nothing to tell the user. */
	| { status: "ignored" }
	| { status: "failed"; reason: string };

export interface PostExitShellDeps {
	lookup: (daemon: DaemonId) => Promise<unknown>;
	start: (room: RoomKey, harness: HarnessKey, argv: string[]) => Promise<void>;
}

const defaultDeps: PostExitShellDeps = {
	lookup: (daemon) => invoke<string[]>("default_shell", { daemon }),
	start: (room, harness, argv) => requestStartShell(room, harness, argv),
};

/** One request per harness at a time: a second Enter while pending does nothing. */
const inFlight = new Set<HarnessKey>();

const isArgv = (value: unknown): value is string[] =>
	Array.isArray(value) && value.length > 0 && value.every((arg) => typeof arg === "string");

const failed = (what: string, err: unknown): ShellStartResult => ({
	status: "failed",
	reason: `${what}: ${err instanceof Error ? err.message : String(err)}`,
});

/** `currentGen` reads the live record's restartGen, null once the harness is gone. */
export async function startPostExitShell(
	room: RoomKey,
	harness: HarnessKey,
	currentGen: () => number | null,
	deps: PostExitShellDeps = defaultDeps,
): Promise<ShellStartResult> {
	const gen = currentGen();
	if (gen === null || inFlight.has(harness)) return { status: "ignored" };
	inFlight.add(harness);
	// Restarted or closed while we asked: the press no longer applies.
	const stale = () => currentGen() !== gen;
	try {
		let argv: unknown;
		try {
			argv = await deps.lookup(splitRoomKey(room).daemon);
		} catch (err) {
			return stale() ? { status: "ignored" } : failed("shell lookup failed", err);
		}
		if (stale()) return { status: "ignored" };
		// Never another daemon's shell as a fallback.
		if (!isArgv(argv)) return { status: "failed", reason: "the host named no shell" };
		try {
			await deps.start(room, harness, argv);
		} catch (err) {
			return failed("start shell refused", err);
		}
		return { status: "started" };
	} finally {
		inFlight.delete(harness);
	}
}
