// The host badge on a room strip tab (#988, D13): which host a room lives
// on. Pure decision; the chip itself is HostBadge.tsx.

import type { DaemonId } from "../daemonKeys.ts";
import { isRemoteDaemon } from "../localDaemon.ts";

/**
 * The text of the host badge for a room (or a group, which is per daemon) on
 * `daemon`, or null for none. A room of the local daemon carries none, and so
 * does every room while the local id is still unknown (`isRemoteDaemon` only
 * says "remote" on proof), so nothing is badged at boot. A name that is
 * empty falls back to the daemon id.
 */
export function hostBadgeText(
	daemon: DaemonId,
	local: string | null,
	hostName: (daemon: DaemonId) => string,
): string | null {
	if (!isRemoteDaemon(daemon, local)) return null;
	const name = hostName(daemon).trim();
	return name === "" ? daemon : name;
}
