// Pure parts of the remote-daemon Settings source (#987): how a command gets
// its `daemon` argument and how a load result is read back for one target.

import type { DaemonId } from "../daemonKeys.ts";
import type { DefaultAgents } from "../prefs.ts";
import type { SpawnSettingsPayload } from "../types.ts";

/** Args for a daemon-backed command. A local target (`null`) sends no `daemon`
 *  key at all, so the call is exactly the one the App-level code makes. */
export function withDaemon(
	daemon: DaemonId | null,
	args?: Record<string, unknown>,
): Record<string, unknown> | undefined {
	if (daemon === null) return args;
	return { ...args, daemon };
}

/** The last finished load or save, tagged with the daemon it came from. */
export interface RemoteSettingsState {
	daemon: DaemonId;
	payload: SpawnSettingsPayload | null;
	error: string | null;
}

export type RemoteSettingsView =
	| { status: "loading" }
	| { status: "error"; message: string }
	| { status: "ready"; payload: SpawnSettingsPayload };

/** What to show for `daemon`: a result tagged with another daemon (a stale
 *  load, a save that finished after the selection moved) is never shown. */
export function remoteSettingsView(
	state: RemoteSettingsState | null,
	daemon: DaemonId,
): RemoteSettingsView {
	if (state === null || state.daemon !== daemon) return { status: "loading" };
	if (state.payload !== null) return { status: "ready", payload: state.payload };
	return { status: "error", message: state.error ?? "Could not load the host's settings." };
}

/** A save's reply: applied unless the selection moved on AND the held state is
 *  already another daemon's, which it would replace and leave on "Loading". */
export function applySaved(
	cur: RemoteSettingsState | null,
	saved: RemoteSettingsState,
	target: DaemonId | null,
): RemoteSettingsState | null {
	return target === saved.daemon || cur?.daemon === saved.daemon ? saved : cur;
}

/** The default agents a daemon's settings carry (absent = none). */
export function defaultAgentsOf(payload: SpawnSettingsPayload | null): DefaultAgents {
	return (payload?.settings.defaultAgents ?? {}) as DefaultAgents;
}

/** The payload with a new default-agent map (what `default_agent_set` returns). */
export function withDefaultAgents(
	payload: SpawnSettingsPayload,
	map: DefaultAgents,
): SpawnSettingsPayload {
	return {
		...payload,
		settings: { ...payload.settings, defaultAgents: map as Record<string, string> },
	};
}
