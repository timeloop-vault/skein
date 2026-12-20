// Per-host remembered New room choices (#990), keyed by (daemon, path). The
// local daemon keeps the existing top-level `{last, folders}` unmigrated; each
// remote daemon gets an entry under `hosts`. Pure.

import type { DaemonId } from "../daemonKeys.ts";
import { type FolderDefaults, type NewRoomMemory, rememberFolder } from "../prefs.ts";

/** The stored memory, `hosts` included (kept as a name for the callers). */
export type HostedNewRoomMemory = NewRoomMemory;

const isLocal = (daemon: DaemonId | null, local: DaemonId | null): boolean =>
	daemon === null || local === null || daemon === local;

export function memoryForDaemon(
	memory: HostedNewRoomMemory,
	daemon: DaemonId | null,
	local: DaemonId | null,
): NewRoomMemory {
	if (isLocal(daemon, local)) return { last: memory.last, folders: memory.folders };
	const entry = memory.hosts?.[daemon as string];
	return entry === undefined
		? { last: null, folders: {} }
		: { last: entry.last, folders: entry.folders };
}

export function withMemoryForDaemon(
	memory: HostedNewRoomMemory,
	daemon: DaemonId | null,
	local: DaemonId | null,
	scoped: NewRoomMemory,
): HostedNewRoomMemory {
	if (isLocal(daemon, local)) return { ...memory, last: scoped.last, folders: scoped.folders };
	return {
		...memory,
		hosts: { ...memory.hosts, [daemon as string]: { last: scoped.last, folders: scoped.folders } },
	};
}

/** Fold a created room into ONE daemon's memory; every other entry stays as it was. */
export function rememberForDaemon(
	memory: HostedNewRoomMemory,
	daemon: DaemonId | null,
	local: DaemonId | null,
	folder: string,
	defaults: Omit<FolderDefaults, "lastUsed">,
): HostedNewRoomMemory {
	const scoped = rememberFolder(memoryForDaemon(memory, daemon, local), folder, defaults);
	return withMemoryForDaemon(memory, daemon, local, scoped);
}
