// The status bar segment for remote hosts (#989): shown only while an enabled
// host is not connected; a click opens Settings, where the Hosts panel is.

import { useHostUi } from "./HostUiContext.tsx";
import { hostsStatusSegment } from "./hostPresence.ts";

export const HostsStatusSeg = () => {
	const { hosts, openHosts } = useHostUi();
	const seg = hostsStatusSegment(hosts);
	if (seg === null) return null;
	return (
		<button type="button" className="seg sk-statusbar-host" title={seg.title} onClick={openHosts}>
			{seg.text}
		</button>
	);
};
