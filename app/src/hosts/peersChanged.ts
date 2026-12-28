// `skein://peers-changed` (#1110): the parser and the notice text of one event.
// Pure; usePeersChangedNotices.ts listens. `daemonId` is the peer the change is
// about, `daemon` the daemon that sent the event. Each side of a link reports
// its own half, so most host events would repeat what this computer says.

import type { NewToast } from "../toastStack.ts";
import { linkReasonText } from "./linkModel.ts";
import type { PeerLinkState } from "./types.ts";

export const PEERS_CHANGED_EVENT = "skein://peers-changed";

const CHANGES = [
	"linked",
	"unlinked",
	"paused",
	"resumed",
	"roomsOn",
	"roomsOff",
	"minted",
	"revoked",
	"state",
] as const;

const STATES: readonly PeerLinkState[] = [
	"connecting",
	"live",
	"offline",
	"paused",
	"incompatible",
	"refused",
];

export type PeerChange = (typeof CHANGES)[number];

export interface PeersChanged {
	daemon: string;
	daemonId: string;
	label: string;
	change: PeerChange;
	state?: PeerLinkState;
	reason?: string;
}

/** The payload, or null when it is malformed. */
export function parsePeersChanged(raw: unknown): PeersChanged | null {
	if (typeof raw !== "object" || raw === null) return null;
	const { daemon, daemonId, label, change, state, reason } = raw as Record<string, unknown>;
	if (
		typeof daemon !== "string" ||
		daemon === "" ||
		typeof daemonId !== "string" ||
		daemonId === "" ||
		typeof label !== "string" ||
		!CHANGES.includes(change as PeerChange) ||
		(state !== undefined && state !== null && !STATES.includes(state as PeerLinkState)) ||
		(reason !== undefined && reason !== null && typeof reason !== "string")
	) {
		return null;
	}
	const p: PeersChanged = { daemon, daemonId, label, change: change as PeerChange };
	if (typeof state === "string") p.state = state as PeerLinkState;
	if (typeof reason === "string") p.reason = reason;
	return p;
}

export const PEER_NAME_MAX = 64;

/** A label is text a user or a peer chose: trimmed and capped. */
function peerName(raw: string | undefined, fallback: string): string {
	const name = [...(raw ?? "").trim()].slice(0, PEER_NAME_MAX).join("").trim();
	return name === "" ? fallback : name;
}

/** An event of this computer's own daemon. The rooms switch has no effect
 *  until agents can open rooms over the link (#1114): update its texts then. */
function localNotice(p: PeersChanged, peer: string): string | null {
	switch (p.change) {
		case "linked":
			return `This computer is now linked to ${peer}.`;
		case "unlinked":
			return `The link to ${peer} was removed.`;
		case "paused":
			return `The link to ${peer} is paused.`;
		case "resumed":
			return `The link to ${peer} is on again.`;
		case "roomsOn":
			return `${peer} is now allowed to start agents on this computer. This has no effect yet.`;
		case "roomsOff":
			return `${peer} can no longer start agents on this computer.`;
		case "minted":
			return `${peer} can now connect to this computer with a link credential.`;
		case "revoked":
			return `The link credential of ${peer} on this computer was revoked.`;
		case "state":
			if (p.state === "refused") {
				return `The link to ${peer} was refused. ${linkReasonText(p.reason)}`;
			}
			if (p.state === "incompatible") {
				return `The link to ${peer} stopped: the two computers run different Skein versions.`;
			}
			return null;
	}
}

/** A host's event about some third daemon. */
function hostNotice(change: PeerChange, peer: string, host: string): string | null {
	switch (change) {
		case "linked":
			return `${host} is now linked to ${peer}.`;
		case "unlinked":
			return `${host} removed its link to ${peer}.`;
		case "roomsOn":
			return `${peer} is now allowed to start agents on ${host}. This has no effect yet.`;
		case "roomsOff":
			return `${peer} can no longer start agents on ${host}.`;
		case "minted":
			return `${peer} can now connect to ${host} with a link credential.`;
		case "revoked":
			return `The link credential of ${peer} on ${host} was revoked.`;
		case "paused":
		case "resumed":
		case "state":
			return null;
	}
}

/** The toast text of an event, or null when it gets none. `localId` is this
 *  computer's daemon, `hostName` the name of a paired host. */
export function peersNotice(
	p: PeersChanged,
	localId: string | null,
	hostName: (daemonId: string) => string | undefined,
): string | null {
	if (localId === null) {
		console.warn("[skein] peers-changed before the local daemon id is known: no notice");
		return null;
	}
	// A paired host goes by the host list's name: a label may be the one a
	// credential was minted with, which can name the wrong machine.
	const peer = peerName(hostName(p.daemonId), peerName(p.label, "another computer"));
	if (p.daemon === localId) return localNotice(p, peer);
	const host = peerName(hostName(p.daemon), "a remote host");
	// About this computer: everything but the rooms switch is the other half of
	// our own link or unlink, and a foreign revoke shows here as `refused`.
	if (p.daemonId === localId) {
		if (p.change === "roomsOn") {
			return `This computer is now allowed to start agents on ${host}. This has no effect yet.`;
		}
		if (p.change === "roomsOff") return `This computer can no longer start agents on ${host}.`;
		return null;
	}
	return hostNotice(p.change, peer, host);
}

/** The notice toast of an event, or null. A rooms-on notice is sticky (#1110),
 *  one per machine that may start agents (`daemonId`) and machine they run on
 *  (`daemon`). Rooms-off does not remove it: the user must see it was on. */
export function peersToast(
	p: PeersChanged,
	localId: string | null,
	hostName: (daemonId: string) => string | undefined,
	id: string,
): NewToast | null {
	const message = peersNotice(p, localId, hostName);
	if (message === null) return null;
	return {
		id,
		room: null,
		harness: null,
		kind: "byoh",
		roomName: "Daemon link",
		harnessName: "",
		state: "info",
		message,
		plain: true,
		stickyKey: p.change === "roomsOn" ? `roomsOn:${p.daemonId}>${p.daemon}` : undefined,
	};
}
