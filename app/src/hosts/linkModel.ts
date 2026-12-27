// Pure model of a host row's "Link daemons" controls (#1110). "Here" is this
// computer's daemon, "the host" the remote one. The daemons are the authority;
// this only says what the row shows and which switch can be used.

import { type HostStatus, isHostConnected } from "./hostsModel.ts";
import type { PeerLinksSnapshot } from "./peerLinksStore.ts";
import type { HostView, PeerEntry } from "./types.ts";

export interface LinkInput {
	host: HostView;
	/** This computer's `dialed` entry for the host. */
	localEntry: PeerEntry | undefined;
	/** The entries of this computer's list, and of the host's, that the rooms
	 *  switch on that side covers (`roomsEntries`). */
	localGrants: PeerEntry[];
	remoteGrants: PeerEntry[];
	/** A list came back: before it, a missing entry says nothing. */
	localKnown: boolean;
	localError: string | null;
	remoteKnown: boolean;
	remoteError: string | null;
}

export interface LinkControl {
	checked: boolean;
	disabled: boolean;
	/** Why it cannot be used; set only when `disabled`. */
	why?: string;
}

export interface LinkRow {
	linked: boolean;
	label: string;
	tone: HostStatus["tone"];
	detail?: string;
	/** A failed read of this computer's list; what is shown may be old. */
	error?: string;
	/** The "Link daemons" switch. */
	link: LinkControl;
	/** Present when the link is refused. */
	linkAgain?: { disabled: boolean; why?: string };
	/** "The host may open rooms here". */
	showRoomsIn: boolean;
	showRoomsOut: boolean;
	roomsIn: LinkControl;
	/** "This computer may open rooms on the host". */
	roomsOut: LinkControl;
	revokeNote?: string;
}

export const REVOKE_PENDING_TEXT =
	"The old link credential will be revoked on the host when it next connects.";

// A Map, so a reason like "toString" finds nothing.
const REASON_TEXT = new Map<string, string>(
	Object.entries({
		unauthorized: "The host no longer accepts this link. Link again.",
		revoked: "The link was revoked on the host. Link again.",
		expired: "The link expired on the host. Link again.",
		replaced:
			"Another connection took over this link, maybe from a copied data folder. Link again to take it back.",
		key_mismatch:
			"The host's key is not the one the link was made with. Link again only if you trust the host.",
		bad_endpoint: "The stored address or key for this link cannot be used. Link again.",
		tls_setup:
			"Skein could not set up a secure connection. Restart or update Skein, then link again.",
		self_link: "The link points back to this computer.",
		wrong_daemon: "A different daemon than the linked one answered. Link again.",
		peer_scope:
			"The host refused the link because it asked for more than it may. Update Skein on both computers, then link again.",
		refused:
			"The host refused the link for a reason this version does not know. Update Skein, then link again.",
		bad_peer_file: "The saved link on this computer cannot be used. Turn it off or link again.",
	}),
);

/** The text for a `refused` link's reason. */
export function linkReasonText(reason: string | undefined): string {
	if (reason === undefined) return "No reason was given. Link again.";
	return REASON_TEXT.get(reason) ?? `The reason was "${reason.slice(0, 64)}". Link again.`;
}

/** `setRooms` on a daemon sets both its dialed link to a peer and its active
 *  accepted credential for it, so both can carry the grant. A dead credential
 *  grants nothing. */
function roomsEntries(peers: PeerEntry[], peer: string | null): PeerEntry[] {
	return peers.filter(
		(p) => p.daemonId === peer && !(p.direction === "accepted" && p.state === "refused"),
	);
}

/** One host's entries, out of the store's lists. */
export function linkInputFor(host: HostView, s: PeerLinksSnapshot): LinkInput {
	const remote = s.hosts[host.daemonId];
	return {
		host,
		localEntry: s.local.peers.find((p) => p.direction === "dialed" && p.daemonId === host.daemonId),
		localGrants: roomsEntries(s.local.peers, host.daemonId),
		remoteGrants: roomsEntries(remote?.peers ?? [], s.localId),
		localKnown: s.local.known,
		localError: s.local.error,
		// Without the local id the host's entry for us cannot be picked out.
		remoteKnown: s.localId !== null && (remote?.known ?? false),
		remoteError: remote?.error ?? null,
	};
}

type State = Pick<LinkRow, "label" | "tone" | "detail">;

function linkState(i: LinkInput): State {
	const e = i.localEntry;
	if (e === undefined) {
		if (i.localKnown) return { label: "not linked", tone: "off" };
		return i.localError === null
			? { label: "checking", tone: "busy" }
			: { label: "unknown", tone: "warn" };
	}
	switch (e.state) {
		case "connecting":
			return { label: "connecting", tone: "busy" };
		case "live":
			return { label: "linked", tone: "ok" };
		case "offline":
			return { label: "offline", tone: "warn", detail: "The link is down. Retrying by itself." };
		case "paused":
			return {
				label: "paused",
				tone: "off",
				detail: i.host.enabled ? "The link is paused." : "Paused because the host is turned off.",
			};
		case "incompatible":
			return {
				label: "version mismatch",
				tone: "warn",
				detail: "The two computers run different Skein versions. Update the older one.",
			};
		case "refused":
			return { label: "refused", tone: "warn", detail: linkReasonText(e.reason) };
	}
}

function control(checked: boolean, why: string | null): LinkControl {
	return why === null ? { checked, disabled: false } : { checked, disabled: true, why };
}

function needsHost(host: HostView, to: string): string | null {
	if (!host.enabled) return `Turn the host on to ${to}.`;
	return isHostConnected(host) ? null : `Connect to the host to ${to}.`;
}

function roomsOutWhy(i: LinkInput): string | null {
	const none = i.remoteGrants.length === 0;
	if (none && i.localEntry === undefined) return "Link the daemons first.";
	const offline = needsHost(i.host, "change this");
	if (offline !== null) return offline;
	if (!i.remoteKnown) {
		return i.remoteError === null
			? "Reading from the host."
			: `Could not read this from the host: ${i.remoteError}`;
	}
	return none ? "The host does not know this link." : null;
}

export function linkRow(i: LinkInput): LinkRow {
	const linked = i.localEntry !== undefined;
	let linkWhy: string | null = null;
	if (!i.localKnown) {
		linkWhy =
			i.localError === null ? "Checking the link state." : "The link state could not be read.";
	} else if (!linked) {
		linkWhy = needsHost(i.host, "link");
	}
	const row: LinkRow = {
		linked,
		...linkState(i),
		link: control(linked, linkWhy),
		showRoomsIn: i.localGrants.length > 0,
		showRoomsOut: linked || i.remoteGrants.length > 0,
		roomsIn: control(
			i.localGrants.some((p) => p.roomsAllowed),
			i.localGrants.length > 0 ? null : "Link the daemons first.",
		),
		roomsOut: control(
			i.remoteGrants.some((p) => p.roomsAllowed),
			roomsOutWhy(i),
		),
	};
	if (i.localEntry?.state === "refused") {
		const why = needsHost(i.host, "link");
		row.linkAgain = why === null ? { disabled: false } : { disabled: true, why };
	}
	if (i.localError !== null) row.error = `Could not read the link state: ${i.localError}`;
	if (i.host.revokePending) row.revokeNote = REVOKE_PENDING_TEXT;
	return row;
}

/** Which rooms switch a confirm is open for. */
export type RoomsDirection = "roomsIn" | "roomsOut";

/** An open "turn on" confirm still makes sense: its row is shown and the
 *  switch is off and usable. */
export function roomsConfirmHolds(row: LinkRow, direction: RoomsDirection): boolean {
	const c = row[direction];
	const shown = direction === "roomsIn" ? row.showRoomsIn : row.showRoomsOut;
	return shown && !c.disabled && !c.checked;
}

export interface RemoveConfirm {
	before: string;
	/** Shown as code between `before` and `after`. */
	command: string | null;
	after: string;
}

/** The question before a host is removed. An unconnected host cannot be told to
 *  revoke the link credential, so say how to do that there. */
export function removeConfirmText(
	host: HostView,
	linked: boolean,
	localId: string | null,
): RemoveConfirm {
	const question = "Remove this host and its keychain token?";
	if (isHostConnected(host) || !(linked || host.revokePending)) {
		return { before: question, command: null, after: "" };
	}
	return {
		before: `${question} The host cannot be told now, so its link credential stays valid there until someone runs `,
		command: localId === null ? "skeind peers revoke" : `skeind peers revoke ${localId}`,
		after: localId === null ? " with this computer's daemon id on it." : " on it.",
	};
}
