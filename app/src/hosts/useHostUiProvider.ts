// The host UI wiring App provides (#989), moved out of App.tsx for its size:
// what the strip, slots and status bar read about remote hosts, and the
// "Open Hosts" request. Opening Hosts shows Settings on the Hosts page; the
// request is dropped as soon as Settings closes, so any other open starts on
// the default page.

import { useEffect, useMemo, useState } from "react";
import type { SettingsPageId } from "../settings/pages.ts";
import type { HostUi } from "./HostUiContext.tsx";
import type { PresenceOf } from "./hostDimming.ts";
import type { HostView } from "./types.ts";

export function useHostUiProvider(
	{ hosts, hostPresenceOf }: { hosts: HostView[]; hostPresenceOf: PresenceOf },
	showSettings: boolean,
	setShowSettings: (show: boolean) => void,
): { hostUi: HostUi; settingsPage: SettingsPageId | undefined } {
	const [settingsPage, setSettingsPage] = useState<SettingsPageId | undefined>();
	useEffect(() => {
		if (!showSettings) setSettingsPage(undefined);
	}, [showSettings]);
	const hostUi = useMemo<HostUi>(
		() => ({
			hosts,
			presenceOf: hostPresenceOf,
			hostName: (daemon) => hosts.find((h) => h.daemonId === daemon)?.name ?? daemon,
			openHosts: () => {
				setSettingsPage("hosts");
				setShowSettings(true);
			},
		}),
		[hosts, hostPresenceOf, setShowSettings],
	);
	return { hostUi, settingsPage };
}
