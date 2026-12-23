// How a remote host's connection state is shown (#989, D6): its rooms live,
// dimmed behind a card, or not at all. Pure: no React, no Tauri.

import type { DaemonState, RefusedReason } from "../daemonState.ts";
import type { HostView } from "./types.ts";

export type HostCardKind =
	| "connecting"
	| "offline"
	| "revoked"
	| "needsUpdate"
	| "newerThanApp"
	| "certificateChanged"
	| "deviceLimit"
	| "wrongDaemon"
	| "badEndpoint"
	| "tlsSetup"
	| "versionMismatch";

export interface HostCard {
	kind: HostCardKind;
	title: string;
	body: string;
	/** The shell's raw message or reason, shown on its own muted line. */
	detail?: string;
	/** A shell command the user runs on the host. */
	command?: string;
	action: "retry" | "openHosts" | "none";
}

export type HostPresence =
	| { kind: "live" }
	| { kind: "hidden" }
	| { kind: "dimmed"; card: HostCard };

/** The one place that decides a disabled host. It may become a dimmed
 *  "disabled" card later; callers only see `hidden`. */
function isDisabled(host: HostView): boolean {
	return !host.enabled;
}

const PAIR_AGAIN = "Pair again in Settings, Hosts.";

/** `{ detail }` for a non-empty trimmed text, else nothing (the key stays absent). */
function detailOf(text: string): { detail?: string } {
	const t = text.trim();
	return t === "" ? {} : { detail: t };
}

function refusedCard(name: string, reason: RefusedReason, message: string): HostCard {
	switch (reason) {
		case "revoked":
		case "unauthorized":
			return {
				kind: "revoked",
				title: "Access revoked",
				body: `This device is no longer paired with ${name}. ${PAIR_AGAIN}`,
				action: "openHosts",
			};
		case "expired":
			return {
				kind: "revoked",
				title: "Access expired",
				body: `This device is no longer paired with ${name}. ${PAIR_AGAIN}`,
				action: "openHosts",
			};
		case "noToken":
			return {
				kind: "revoked",
				title: "No token for this host",
				body: `This device is no longer paired with ${name}. ${PAIR_AGAIN}`,
				action: "openHosts",
			};
		case "keyMismatch":
			return {
				kind: "certificateChanged",
				title: "Certificate changed",
				body: `The key of ${name} is not the one pinned at pairing, so Skein will not connect. If the host was reinstalled, remove it and pair again.`,
				action: "openHosts",
			};
		case "deviceLimit":
			return {
				kind: "deviceLimit",
				title: "Too many connections",
				body: `${name} allows no more connections for this device. Close another Skein window or computer using this pairing, then retry.`,
				action: "retry",
			};
		case "wrongDaemon":
			return {
				kind: "wrongDaemon",
				title: "Different host at this address",
				body: `The address of ${name} now answers as a different daemon. Remove the host and pair again if you trust it.`,
				action: "openHosts",
			};
		case "badEndpoint":
			return {
				kind: "badEndpoint",
				title: "Host address not usable",
				body: `The stored address or key for ${name} is not usable. Remove the host and pair again.`,
				action: "openHosts",
			};
		case "tlsSetup":
			return {
				kind: "tlsSetup",
				title: "Secure connection not set up",
				body: `Skein on this computer could not set up a secure connection to ${name}. Restart or update Skein, then retry.`,
				action: "retry",
			};
		default: {
			// A reason this build does not know: show the shell's own message.
			reason satisfies never;
			return {
				kind: "offline",
				title: "Host refused this device",
				body: message,
				action: "openHosts",
			};
		}
	}
}

function mismatchCard(name: string, s: Extract<DaemonState, { state: "mismatch" }>): HostCard {
	const host = Number(s.daemon);
	const app = Number(s.app);
	const numeric =
		s.kind === "protocol" &&
		s.daemon.trim() !== "" &&
		s.app.trim() !== "" &&
		Number.isFinite(host) &&
		Number.isFinite(app) &&
		host !== app;
	if (!numeric) {
		return {
			kind: "versionMismatch",
			title: "Version mismatch",
			body: `${name} does not match this app (${s.kind} mismatch: host ${s.daemon}, app ${s.app}).`,
			action: "retry",
		};
	}
	if (host < app) {
		return {
			kind: "needsUpdate",
			title: "Host needs update",
			body: `${name} speaks protocol ${s.daemon}. This app speaks protocol ${s.app}. Run this on the host, then retry.`,
			command: "skeind update",
			action: "retry",
		};
	}
	return {
		kind: "newerThanApp",
		title: "Host is newer than this app",
		body: `${name} speaks protocol ${s.daemon}. This app speaks protocol ${s.app}. Update Skein in Settings, About, then retry.`,
		action: "retry",
	};
}

function cardFor(host: HostView, s: DaemonState | null): HostCard | null {
	const name = host.name;
	if (s === null) {
		// Enabled but no state yet: the shell has not reported.
		return { kind: "connecting", title: `Connecting to ${name}`, body: "", action: "none" };
	}
	switch (s.state) {
		case "connected":
			return null;
		case "connecting":
			return { kind: "connecting", title: `Connecting to ${name}`, body: "", action: "none" };
		case "reconnecting":
			return {
				kind: "offline",
				title: "Host offline",
				body: `${name} cannot be reached. Skein is reconnecting by itself.`,
				action: "none",
			};
		case "failed":
			return {
				kind: "offline",
				title: "Host offline",
				body: `${name} cannot be reached. Skein retries by itself.`,
				...detailOf(s.message),
				action: "retry",
			};
		case "stopped":
			return {
				kind: "offline",
				title: "Host offline",
				body: `The connection to ${name} was stopped. Retry now connects again.`,
				...detailOf(s.reason),
				action: "retry",
			};
		case "mismatch":
			return mismatchCard(name, s);
		case "refused":
			return refusedCard(name, s.reason, s.message);
	}
}

export function hostPresence(host: HostView): HostPresence {
	if (isDisabled(host)) return { kind: "hidden" };
	const card = cardFor(host, host.state);
	return card === null ? { kind: "live" } : { kind: "dimmed", card };
}

const SHORT: Record<HostCardKind, string> = {
	connecting: "connecting",
	offline: "offline",
	revoked: "revoked",
	needsUpdate: "needs update",
	newerThanApp: "newer than this app",
	certificateChanged: "certificate changed",
	deviceLimit: "refused",
	wrongDaemon: "refused",
	badEndpoint: "refused",
	tlsSetup: "refused",
	versionMismatch: "refused",
};

/** The status bar segment: null while every enabled host is connected. A host
 *  that is only `connecting` does not count, so start-up shows nothing; a
 *  `reconnecting` one does. */
export function hostsStatusSegment(hosts: HostView[]): { text: string; title: string } | null {
	const bad: { name: string; short: string }[] = [];
	for (const h of hosts) {
		const p = hostPresence(h);
		if (p.kind !== "dimmed" || p.card.kind === "connecting") continue;
		bad.push({ name: h.name, short: SHORT[p.card.kind] });
	}
	const first = bad[0];
	if (first === undefined) return null;
	const lines = bad.map((b) => `${b.name}: ${b.short}`);
	if (bad.length === 1) return { text: lines[0] ?? "", title: lines[0] ?? "" };
	return { text: `${bad.length} hosts not connected`, title: lines.join("\n") };
}
