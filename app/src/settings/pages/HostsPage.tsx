import { SettingsHosts } from "../../hosts/SettingsHosts.tsx";
import type { useHosts } from "../../hosts/useHosts.ts";
import { DaemonSettings } from "../../SettingsDaemon.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const HostsPage = ({
	api,
	stopDaemonOnQuit,
	onStopDaemonOnQuit,
}: Pick<SettingsDialogProps, "stopDaemonOnQuit" | "onStopDaemonOnQuit"> & {
	api: ReturnType<typeof useHosts>;
}) => (
	<>
		<SettingsPageHeader
			title="Hosts"
			description="Computers whose daemons Skein can connect to. A host's token is kept in the OS keychain, never in a file."
		/>
		<SettingsHosts api={api} />
		<DaemonSettings stopOnQuit={stopDaemonOnQuit} onChange={onStopDaemonOnQuit} />
	</>
);
