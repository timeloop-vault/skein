import type { DaemonId } from "./daemonKeys.ts";
import { pathScopeWording } from "./newRoomHosts/hostChoice.ts";

// Pure rules behind `useFolderInspect` (#990).

/** The folder an inspect settled, tied to the target it was asked of. */
export interface SettledFolder {
	target: DaemonId | null;
	folder: string;
}

/** The settled folder to use for `target`: `""` until an inspect for that
 *  very target has settled, so no request about one host's folder goes to
 *  another daemon. */
export function settledFolderFor(settled: SettledFolder, target: DaemonId | null): string {
	return settled.target === target ? settled.folder : "";
}

/** A host's refusal of a path for scope: the folder stays unresolved. Any
 *  other inspect error keeps its old reading (not a repo, still usable). */
export function isPathScopeRefusal(message: string): boolean {
	return pathScopeWording(message) !== message;
}
