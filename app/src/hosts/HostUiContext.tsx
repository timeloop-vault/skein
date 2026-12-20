// What the strip, the workspace slots and the status bar need to know about
// remote hosts (#989), provided once by App so the strip components need no
// new props. The default is "no hosts": every room reads as live.

import { createContext, useContext } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import type { PresenceOf } from "./hostDimming.ts";
import type { HostView } from "./types.ts";

export interface HostUi {
	hosts: HostView[];
	presenceOf: PresenceOf;
	hostName: (daemon: DaemonId) => string;
	/** Opens Settings, where the Hosts panel lives. */
	openHosts: () => void;
}

export const HostUiContext = createContext<HostUi>({
	hosts: [],
	presenceOf: () => null,
	hostName: (daemon) => daemon,
	openHosts: () => {},
});

export const useHostUi = (): HostUi => useContext(HostUiContext);
