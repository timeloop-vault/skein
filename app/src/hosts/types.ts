// Wire types of the Settings > Hosts commands (#987). Mirrors the Rust side.

import type { DaemonState } from "../daemonState.ts";

export interface HostView {
	daemonId: string;
	name: string;
	address: string;
	port: number;
	keyHash: string;
	deviceId: string;
	enabled: boolean;
	/** null when the host is disabled or has no connection. */
	state: DaemonState | null;
}

export const HOST_ERROR_CODES = [
	"invalid_address",
	"invalid_port",
	"invalid_pairing_string",
	"no_keychain",
	"keychain_failed",
	"key_mismatch",
	"pairing_refused",
	"invalid_name",
	"rate_limited",
	"unreachable",
	"timeout",
	"interrupted",
	"server_error",
	"protocol",
	"is_local",
	"unknown_host",
	"store_failed",
] as const;

export type HostErrorCode = (typeof HOST_ERROR_CODES)[number];

export interface HostError {
	code: string;
	message: string;
	retryAfterSecs?: number | null;
}

export interface PairArgs {
	address: string;
	port: number;
	pairingString: string;
	deviceName: string;
}

/** True for a caught invoke rejection that is a HostError. */
export function isHostError(e: unknown): e is HostError {
	if (typeof e !== "object" || e === null) return false;
	const o = e as Record<string, unknown>;
	return typeof o.code === "string" && typeof o.message === "string";
}
