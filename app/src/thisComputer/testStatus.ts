// Test fixture only.

import type { AcceptStatus } from "./types.ts";

export const status = (over: Partial<AcceptStatus> = {}): AcceptStatus => ({
	enabled: true,
	address: "192.168.1.5",
	port: 7443,
	state: "listening",
	setByStartCommand: false,
	workspaceRootSetByStartCommand: false,
	connectedDevices: 0,
	appConnected: true,
	...over,
});
