// Pure state of "Pair a device" (#1210). The pairing string is a secret: it
// lives only in this state, which the card keeps in React, and every phase but
// "open" is without it. Never log it.

import type { AcceptAddress, AcceptStatus, OpenPairing } from "./types.ts";

export type PairingPhase =
	| { kind: "idle" }
	| { kind: "opening" }
	| { kind: "open"; pairing: string; expiresMs: number; now: number }
	| { kind: "expired" }
	| { kind: "paired"; name: string }
	| { kind: "failed"; error: string };

export interface PairingState {
	/** The newest request; an answer to any other is ignored. */
	seq: number;
	phase: PairingPhase;
}

export type PairingAction =
	| { type: "request"; seq: number }
	| { type: "opened"; seq: number; opened: OpenPairing; now: number }
	| { type: "failed"; seq: number; error: unknown }
	| { type: "tick"; now: number }
	| { type: "paired"; name: string }
	/** "Done", or accepting was turned off. */
	| { type: "close" };

export const PAIRING_IDLE: PairingState = { seq: 0, phase: { kind: "idle" } };

const openPhase = (pairing: string, expiresMs: number, now: number): PairingPhase =>
	now >= expiresMs ? { kind: "expired" } : { kind: "open", pairing, expiresMs, now };

export function pairingReducer(s: PairingState, a: PairingAction): PairingState {
	const { phase } = s;
	switch (a.type) {
		case "request":
			return { seq: a.seq, phase: { kind: "opening" } };
		case "opened":
			if (a.seq !== s.seq || phase.kind !== "opening") return s;
			return { seq: s.seq, phase: openPhase(a.opened.pairing, a.opened.expiresMs, a.now) };
		case "failed":
			if (a.seq !== s.seq || phase.kind !== "opening") return s;
			return { seq: s.seq, phase: { kind: "failed", error: pairingErrorText(a.error) } };
		case "tick":
			if (phase.kind !== "open") return s;
			return { seq: s.seq, phase: openPhase(phase.pairing, phase.expiresMs, a.now) };
		case "paired":
			// While opening, the event is about an older code.
			if (phase.kind !== "open" && phase.kind !== "expired") return s;
			return { seq: s.seq, phase: { kind: "paired", name: a.name } };
		case "close":
			return phase.kind === "idle" ? s : { seq: s.seq, phase: { kind: "idle" } };
	}
}

export function countdownText(expiresMs: number, now: number): string {
	const secs = Math.max(0, Math.ceil((expiresMs - now) / 1000));
	return `Works once, for ${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")} more`;
}

export function pairingErrorText(e: unknown): string {
	const code = String(e);
	if (code === "not_listening") {
		return "This computer is not listening yet. Try again when it is.";
	}
	if (code.startsWith("tls_identity_unavailable")) {
		return "The key for secure connections could not be read or made.";
	}
	return `Could not make a code (${code}).`;
}

/** The help under the button; null while a device can be paired. */
export function pairingBlockedText(status: AcceptStatus | null): string | null {
	if (status?.state === "listening") return null;
	if (status?.state === "retrying") {
		return "Skein is not listening yet. You can pair a device once it is.";
	}
	return "Turn on accepting connections first.";
}

export type PairAddress = { all: false; address: string } | { all: true; ipv4Only: boolean };

/** What the other computer has to type as the address. */
export function pairAddress(status: AcceptStatus): PairAddress {
	const bound = status.listening?.replace(/:\d+$/, "").replace(/^\[(.*)\]$/, "$1");
	const address = status.address ?? bound ?? "";
	if (address === "0.0.0.0") return { all: true, ipv4Only: true };
	if (address === "::") return { all: true, ipv4Only: false };
	return { all: false, address };
}

export function usableAddresses(found: readonly AcceptAddress[], ipv4Only: boolean): string[] {
	const all = found.map((a) => a.address).filter((a) => !ipv4Only || !a.includes(":"));
	return [...new Set(all)];
}

export type PairingFocus = "steps" | "done" | "opener" | null;

/** Where focus goes when the phase changes. `ours` is false while it is on
 *  something outside the card, which is then left alone. */
export function pairingFocus(
	prev: PairingPhase["kind"],
	next: PairingPhase["kind"],
	ours: boolean,
): PairingFocus {
	if (!ours || prev === next) return null;
	if (next === "open") return "steps";
	if (next === "paired") return "done";
	return next === "opening" ? null : "opener";
}
