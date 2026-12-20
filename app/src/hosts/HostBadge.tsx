import type { DaemonId } from "../daemonKeys.ts";
import { localDaemonId } from "../localDaemon.ts";
import { useHostUi } from "./HostUiContext.tsx";
import { hostBadgeText } from "./hostBadge.ts";

/// A small muted chip naming the host of a remote room's tab (#988); nothing
/// for a local room. Still shown on a dimmed offline tab.
export const HostBadge = ({ daemon }: { daemon: DaemonId }) => {
	const { hostName } = useHostUi();
	const text = hostBadgeText(daemon, localDaemonId(), hostName);
	if (text === null) return null;
	return <span className="sk-host-badge">{text}</span>;
};
