// Pure model of the Settings > Hosts section (#987): form validation, applying
// daemon-state events to the list, and the status line of a host. The Rust
// side is the authority on every rule here; these only keep the form honest.

import type { DaemonState, DaemonStatePayload, HostOs, RefusedReason } from "../daemonState.ts";
import type { HostView } from "./types.ts";

export function validateAddress(raw: string): string | null {
	const a = raw.trim();
	if (a === "") return "Enter the host's address.";
	if (/\s/.test(a)) return "An address has no spaces.";
	if (a.includes("://") || a.includes("/"))
		return "Enter just the host name or IP, no scheme or path.";
	return null;
}

/// `value` is the raw input string: a port 1..65535 or an error text.
export function validatePort(raw: string): { port: number } | { error: string } {
	const t = raw.trim();
	if (t === "") return { error: "Enter a port." };
	if (!/^\d+$/.test(t)) return { error: "A port is a whole number." };
	const n = Number(t);
	if (n < 1 || n > 65535) return { error: "A port is between 1 and 65535." };
	return { port: n };
}

/// `skeinpair1.<code>.<key hash>`: shape only.
export function looksLikePairingString(raw: string): boolean {
	const parts = raw.trim().split(".");
	return parts.length === 3 && parts[0] === "skeinpair1" && parts[1] !== "" && parts[2] !== "";
}

export interface PairForm {
	address: string;
	port: string;
	pairingString: string;
	deviceName: string;
}

export function canSubmitPair(f: PairForm): boolean {
	return (
		validateAddress(f.address) === null &&
		"port" in validatePort(f.port) &&
		looksLikePairingString(f.pairingString) &&
		f.deviceName.trim() !== ""
	);
}

/// Errors raised before the pairing code left this device: the code is still
/// unspent, so the form keeps it. Every other error (including a code this
/// build does not know) may have burned it, so the form clears it.
const CODE_NOT_SENT: ReadonlySet<string> = new Set([
	"invalid_address",
	"invalid_port",
	"invalid_pairing_string",
	"invalid_name",
	"no_keychain",
	"key_mismatch",
	"rate_limited",
	"unreachable",
]);

export function keepsPairingString(code: string): boolean {
	return CODE_NOT_SENT.has(code);
}

/// Applies a `skein://daemon-state` payload to the host it names. Local events
/// and unknown ids change nothing (the same array comes back).
export function applyDaemonState(hosts: HostView[], p: DaemonStatePayload): HostView[] {
	if (p.isLocal || p.daemonId === null) return hosts;
	const i = hosts.findIndex((h) => h.daemonId === p.daemonId);
	const host = hosts[i];
	if (host === undefined) return hosts;
	const { daemonId: _id, isLocal: _local, ...state } = p;
	const next = state as DaemonState;
	if (JSON.stringify(host.state) === JSON.stringify(next)) return hosts;
	const out = hosts.slice();
	out[i] = { ...host, state: next };
	return out;
}

/** The system a host's daemon runs on; known only while it is connected. */
export function hostOs(host: HostView | undefined): HostOs | undefined {
	return host?.state?.state === "connected" ? host.state.os : undefined;
}

export interface HostStatus {
	label: string;
	tone: "ok" | "busy" | "warn" | "off";
	detail?: string;
	action?: "retry" | "repair";
}

/// For a protocol mismatch the shell fills `daemon` with the host's
/// PROTO_VERSION and `app` with this app's, both u32 as strings
/// (daemon_conn/remote.rs `classify_remote`, from `ConnectError::VersionMismatch`).
/// A `build` mismatch is only ever built for the local daemon.
function protocolMismatch(daemon: string, app: string): string {
	return Number(daemon) < Number(app)
		? `The host speaks an older protocol version (${daemon}) than this app (${app}). Run \`skeind update\` on the host.`
		: `The host speaks a newer protocol version (${daemon}) than this app (${app}). Update Skein.`;
}

const REPAIR_DETAIL: Partial<Record<RefusedReason, string>> = {
	revoked: "This device was revoked on the host. Pair again.",
	expired: "This device's pairing expired. Pair again.",
	unauthorized: "The host no longer accepts this device's token. Pair again.",
	keyMismatch: "The host's key changed since pairing. Pair again if you trust it.",
	noToken: "The device token is missing from the keychain. Pair again.",
	wrongDaemon: "This address now answers as a different daemon. Pair again.",
	badEndpoint:
		"The stored address or key for this host is not usable. Remove the host and pair again.",
};

/** The host is enabled and its connection is up. */
export function isHostConnected(host: HostView): boolean {
	return host.enabled && host.state?.state === "connected";
}

export function hostStatus(host: HostView): HostStatus {
	if (!host.enabled) return { label: "disabled", tone: "off" };
	const s = host.state;
	if (s === null) return { label: "not connected", tone: "off" };
	switch (s.state) {
		case "connecting":
			return { label: "connecting", tone: "busy" };
		case "reconnecting":
			return { label: "reconnecting", tone: "busy" };
		case "connected":
			return { label: "connected", tone: "ok" };
		case "failed":
			return {
				label: "offline",
				tone: "warn",
				detail: `${s.message} Retrying by itself.`,
				action: "retry",
			};
		case "stopped":
			return { label: "stopped", tone: "warn", detail: s.reason, action: "retry" };
		case "mismatch":
			return {
				label: "version mismatch",
				tone: "warn",
				detail:
					s.kind === "protocol"
						? protocolMismatch(s.daemon, s.app)
						: `Build mismatch: host ${s.daemon}, this app ${s.app}.`,
				action: "retry",
			};
		case "refused":
			if (s.reason === "deviceLimit") {
				return {
					label: "refused",
					tone: "warn",
					detail:
						"This device already has the most connections the host allows, for example from several Skein windows or computers sharing this pairing. Close one, then retry.",
					action: "retry",
				};
			}
			if (s.reason === "tlsSetup") {
				return {
					label: "refused",
					tone: "warn",
					detail:
						"Skein on this computer could not set up a secure connection. Restart or update Skein, then retry.",
					action: "retry",
				};
			}
			return {
				label: "refused",
				tone: "warn",
				detail: REPAIR_DETAIL[s.reason] ?? s.message,
				action: "repair",
			};
	}
}
