// "Paired devices" on Settings > This computer (#1210): the devices list of
// the local daemon, also while accepting is off so a device can be revoked.

import { useState, useSyncExternalStore } from "react";
import { daemonStateStore } from "../daemonStateMirror.ts";
import { HostDevices } from "../hosts/HostDevices.tsx";
import { localDaemonId } from "../localDaemon.ts";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { useAcceptStatus } from "./useAcceptStatus.ts";
import { useDevicePaired } from "./useDevicePaired.ts";

export const ThisComputerDevices = () => {
	// The id is noted before the daemon state store tells its subscribers.
	const daemonId = useSyncExternalStore(daemonStateStore.subscribe, localDaemonId);
	const connected = useAcceptStatus()?.connectedDevices;
	const [paired, setPaired] = useState(0);
	useDevicePaired(() => setPaired((n) => n + 1));

	if (daemonId === null) {
		return (
			<SettingsCard heading="Paired devices">
				<SettingsRow help="Loading devices..." control={null} />
			</SettingsCard>
		);
	}
	return (
		<HostDevices
			daemonId={daemonId}
			heading="Paired devices"
			reload={`${paired}:${connected ?? ""}`}
			emptyText="No devices are paired with this computer."
		/>
	);
};
