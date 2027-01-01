// The host UI wiring App provides (#989), moved out of App.tsx for its size:
// what the strip, slots and status bar read about remote hosts, and the
// "Open Hosts" request, which opens Settings on the Hosts page (#1041: through
// the shared openSettingsPage path).

import { useMemo } from "react";
import type { SettingsPageId } from "../settings/pages.ts";
import type { HostUi } from "./HostUiContext.tsx";
import type { PresenceOf } from "./hostDimming.ts";
import type { HostView } from "./types.ts";

export function useHostUiProvider(
	{ hosts, hostPresenceOf }: { hosts: HostView[]; hostPresenceOf: PresenceOf },
	openSettingsPage: (id: SettingsPageId) => void,
): HostUi {
	return useMemo<HostUi>(
		() => ({
			hosts,
			presenceOf: hostPresenceOf,
			hostName: (daemon) => hosts.find((h) => h.daemonId === daemon)?.name ?? daemon,
			openHosts: () => openSettingsPage("hosts"),
			openThisComputer: () => openSettingsPage("thisComputer"),
		}),
		[hosts, hostPresenceOf, openSettingsPage],
	);
}
