// Pure logic of the per-host devices list (#988, design D11): sorting, row
// text, the confirm wording and when the section shows. `now` is a parameter.

import { relativeTime } from "../controlCenter/relativeTime.ts";
import { isHostConnected } from "./hostsModel.ts";
import type { DeviceEntry, HostView } from "./types.ts";

/** The devices section shows only while the host's connection is up. */
export function showDevices(host: HostView): boolean {
	return isHostConnected(host);
}

/** Revoking this app's own device makes the host close our connection, so a
 *  failing revoke call (or a failing reload) is expected there, not an error. */
export function revokeRejectionExpected(d: Pick<DeviceEntry, "own">): boolean {
	return d.own;
}

/** Own first, then active by last use (newest first), revoked last. */
export function sortDevices(devices: readonly DeviceEntry[]): DeviceEntry[] {
	const rank = (d: DeviceEntry): number => (d.revokedMs !== undefined ? 2 : d.own ? 0 : 1);
	return [...devices].sort((a, b) => {
		const r = rank(a) - rank(b);
		if (r !== 0) return r;
		const used = (b.lastUsedMs ?? -1) - (a.lastUsedMs ?? -1);
		if (used !== 0) return used;
		return a.name.localeCompare(b.name) || a.id.localeCompare(b.id);
	});
}

/** UTC calendar date, "2026-12-20". */
export function dateText(ms: number): string {
	return new Date(ms).toISOString().slice(0, 10);
}

/** The wire names of the client kinds; anything else shows no text. */
const KIND_TEXT: ReadonlyMap<string, string> = new Map([
	["app", "Skein app"],
	["cli", "Command line"],
	["daemon", "Linked computer"],
	["tray", "Tray"],
]);

export interface DeviceRowText {
	kind?: string;
	name: string;
	own: boolean;
	created: string;
	lastUsed: string;
	expiry?: string;
	revoked?: string;
	connections?: string;
	canRevoke: boolean;
}

export function deviceRowText(d: DeviceEntry, now: number): DeviceRowText {
	const text: DeviceRowText = {
		name: d.name,
		own: d.own,
		created: `Paired ${dateText(d.createdMs)}`,
		lastUsed:
			d.lastUsedMs === undefined
				? "Last used never"
				: `Last used ${relativeTime(d.lastUsedMs, now)}`,
		canRevoke: d.revokedMs === undefined,
	};
	const kind = d.kind === undefined ? undefined : KIND_TEXT.get(d.kind);
	if (kind !== undefined) text.kind = kind;
	if (d.expiresMs !== undefined) {
		text.expiry =
			d.expiresMs <= now ? `Expired ${dateText(d.expiresMs)}` : `Expires ${dateText(d.expiresMs)}`;
	}
	if (d.revokedMs !== undefined) text.revoked = `Revoked ${dateText(d.revokedMs)}`;
	if (d.connections > 0) {
		text.connections = d.connections === 1 ? "1 connection" : `${d.connections} connections`;
	}
	return text;
}

export function revokeConfirmText(d: DeviceEntry): string {
	return d.own
		? "Revoke this device? This app is disconnected from the host and must be paired again with a new pairing string from the host."
		: `Revoke ${d.name}? It is disconnected at once and must be paired again.`;
}
