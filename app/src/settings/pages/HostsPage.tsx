import { SettingsHosts } from "../../hosts/SettingsHosts.tsx";
import type { useHosts } from "../../hosts/useHosts.ts";
import { DaemonSettings } from "../../SettingsDaemon.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";

// Background daemon sits here until slice 3 moves it.
export const HostsPage = ({
	api,
	stopDaemonOnQuit,
	onStopDaemonOnQuit,
}: Pick<SettingsDialogProps, "stopDaemonOnQuit" | "onStopDaemonOnQuit"> & {
	api: ReturnType<typeof useHosts>;
}) => (
	<>
		<SettingsHosts api={api} />
		<DaemonSettings stopOnQuit={stopDaemonOnQuit} onChange={onStopDaemonOnQuit} />
	</>
);
