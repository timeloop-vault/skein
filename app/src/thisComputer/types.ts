// Wire shapes of "this computer accepts connections" (#1210), mirroring
// skein-proto's `accept.rs` and the shell's commands.

export type AcceptState = "off" | "listening" | "retrying";

export interface AcceptStatus {
	enabled: boolean;
	address?: string;
	port: number;
	workspaceRoot?: string;
	state: AcceptState;
	/** The bound `ip:port`, only while listening. */
	listening?: string;
	error?: string;
	workspaceRootError?: string;
	setByStartCommand: boolean;
	workspaceRootSetByStartCommand: boolean;
	/** A refusal code: no listener is opened. */
	unsupported?: string;
	/** Distinct paired devices with a live connection. */
	connectedDevices: number;
	appConnected: boolean;
}

/** What `accept_set` changes; an absent field is unchanged. */
export interface AcceptChange {
	enabled?: boolean;
	address?: string;
	port?: number;
	workspaceRoot?: string;
}

export interface AcceptAddress {
	address: string;
	interface: string;
}

export interface AcceptLocalInfo {
	addresses: AcceptAddress[];
	program?: string;
}

export interface OpenPairing {
	/** A secret: never log it. */
	pairing: string;
	expiresMs: number;
	keyHash: string;
}

export interface DevicePaired {
	deviceId: string;
	name: string;
}
