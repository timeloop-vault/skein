// The host UI wiring App provides (#989), moved out of App.tsx for its size:
// what the strip, slots and status bar read about remote hosts, and the
// "Open Hosts" request. Opening Hosts shows Settings scrolled to the Hosts
// section; the request is dropped as soon as Settings closes, so any other
// open starts at the top.

import { useEffect, useMemo, useState } from "react";
import type { SettingsSection } from "../useSettingsSectionScroll.ts";
import type { HostUi } from "./HostUiContext.tsx";
import type { PresenceOf } from "./hostDimming.ts";
import type { HostView } from "./types.ts";

export function useHostUiProvider(
	{ hosts, hostPresenceOf }: { hosts: HostView[]; hostPresenceOf: PresenceOf },
	showSettings: boolean,
	setShowSettings: (show: boolean) => void,
): { hostUi: HostUi; settingsSection: SettingsSection | undefined } {
	const [settingsSection, setSettingsSection] = useState<SettingsSection | undefined>();
	useEffect(() => {
		if (!showSettings) setSettingsSection(undefined);
	}, [showSettings]);
	const hostUi = useMemo<HostUi>(
		() => ({
			hosts,
			presenceOf: hostPresenceOf,
			hostName: (daemon) => hosts.find((h) => h.daemonId === daemon)?.name ?? daemon,
			openHosts: () => {
				setSettingsSection("hosts");
				setShowSettings(true);
			},
		}),
		[hosts, hostPresenceOf, setShowSettings],
	);
	return { hostUi, settingsSection };
}
