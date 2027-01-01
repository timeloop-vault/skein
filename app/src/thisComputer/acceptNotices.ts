// The two security notices of accepting connections (#1210): when it turns on,
// and when a device pairs. Pure; useAcceptNotices.ts sends them.

import type { AcceptStatus } from "./types.ts";

export interface AcceptNotice {
	title: string;
	body: string;
}

export const DEVICE_NAME_MAX = 60;

/** Where other computers connect, an IPv6 address in brackets. */
export function acceptEndpoint(s: AcceptStatus): string {
	if (s.address === undefined) return s.listening ?? `port ${s.port}`;
	const host = s.address.includes(":") ? `[${s.address}]` : s.address;
	return `${host}:${s.port}`;
}

/** The notice for a change of status. Only leaving "off" is one: the first
 *  status (app start) and listening <-> retrying are not. */
export function turnedOnNotice(
	previous: AcceptStatus | null,
	next: AcceptStatus | null,
): AcceptNotice | null {
	if (previous === null || next === null) return null;
	if (previous.state !== "off" || next.state === "off") return null;
	return {
		title: "Skein accepts connections",
		body: `Other computers can connect to this one on ${acceptEndpoint(next)}.`,
	};
}

/** The name comes from the other device: no control or format characters
 *  (newlines, direction overrides), no noncharacters (illegal in the XML of a
 *  Windows toast) and a bounded length. */
export function deviceName(raw: string): string {
	const clean = raw.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Noncharacter_Code_Point}]/gu, "").trim();
	const name = [...clean].slice(0, DEVICE_NAME_MAX).join("").trim();
	return name === "" ? "An unnamed device" : name;
}

export function devicePairedNotice(name: string): AcceptNotice {
	return {
		title: "New device paired",
		body: `${deviceName(name)} can now log in to this computer as you.`,
	};
}
