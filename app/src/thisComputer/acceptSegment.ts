// What the status bar says about accepting connections (#1210). Pure.

import { acceptEndpoint } from "./acceptNotices.ts";
import type { AcceptStatus } from "./types.ts";

export interface AcceptSegment {
	text: string;
	title: string;
}

/** Null (no segment) while the status is unknown or off. */
export function acceptSegment(s: AcceptStatus | null): AcceptSegment | null {
	if (s === null || s.state === "off") return null;
	if (s.state === "retrying") {
		return {
			text: "Accepting: waiting",
			title: s.error ?? `Not listening on ${acceptEndpoint(s)} yet.`,
		};
	}
	const n = s.connectedDevices;
	return {
		text: n === 0 ? "Accepting" : `Accepting · ${n} ${n === 1 ? "device" : "devices"}`,
		title: `This computer accepts connections on ${acceptEndpoint(s)}.`,
	};
}
