// Pure logic of Settings → Trusted folders (#1134): sorting, row and page
// wording, error classification and the lines for unreachable hosts.

import { hostStatus, isHostConnected } from "../hosts/hostsModel.ts";
import type { HostView } from "../hosts/types.ts";

export interface TrustedFolder {
	/** Opaque: React key and removal only, never shown. */
	key: string;
	folder: string;
	trustedAtMs: number;
	origin: "local" | "remote";
}

export interface TrustedFolderList {
	folders: TrustedFolder[];
	/** Folders outside a remote client's scope. */
	hidden: number;
}

export const TRUST_NOTES: readonly string[] = [
	"This is only Skein's own record. A folder that Claude Code itself trusts stays trusted.",
	"After you remove a folder, the next structured start in it asks again, unless another folder trusted on that host or Claude Code's own record still covers it.",
	"Removing a folder does not stop a running session.",
];

export const ALREADY_GONE_NOTICE =
	"That folder was already removed, or cannot be removed from here. The list was reloaded.";

export const UNSUPPORTED_TEXT =
	"This host's skeind does not support this list. Update it with skeind update.";

/** Newest first; the path breaks ties. */
export function sortFolders(folders: readonly TrustedFolder[]): TrustedFolder[] {
	return [...folders].sort(
		(a, b) => b.trustedAtMs - a.trustedAtMs || a.folder.localeCompare(b.folder),
	);
}

/** Local date and time, "2026-12-20 14:05". */
export function trustedAtText(ms: number): string {
	const d = new Date(ms);
	const two = (n: number): string => String(n).padStart(2, "0");
	return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
}

export function originText(origin: TrustedFolder["origin"]): string {
	return origin === "local" ? "Answered on the host" : "Answered from a paired client";
}

/** The host as named mid-sentence: only our own label loses its capital, a
 *  host's name is never changed. */
export function hostInSentence(isLocal: boolean, name: string): string {
	return isLocal ? "this computer" : name;
}

export function removedText(folder: string): string {
	return `Removed ${folder} from the trusted folders.`;
}

export function emptyText(host: string): string {
	return `No folders are trusted in Skein on ${host}.`;
}

export function hiddenText(hidden: number): string | null {
	if (hidden <= 0) return null;
	const what = hidden === 1 ? "folder is" : "folders are";
	return `${hidden} more trusted ${what} outside what this client may see. Manage them on the host itself.`;
}

const messageOf = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/** Newest load wins: call once per load; the check it returns is true until a
 *  later load has started. */
export function loadSequence(): () => () => boolean {
	let latest = 0;
	return () => {
		const mine = ++latest;
		return () => mine === latest;
	};
}

/** A skeind that cannot decode the request answers
 *  "malformed request: unknown variant ..." (transport/connection.rs). */
export function trustedErrorText(e: unknown): string {
	const message = messageOf(e);
	return /^malformed request:.*unknown variant/s.test(message) ? UNSUPPORTED_TEXT : message;
}

export type RemoveFailure = { kind: "gone" } | { kind: "error"; message: string };

/** `gone`: the daemon has no such folder for us, so the list is stale. */
export function removeFailure(e: unknown): RemoveFailure {
	return messageOf(e).startsWith("unknown_folder:")
		? { kind: "gone" }
		: { kind: "error", message: trustedErrorText(e) };
}

export interface UnreachableHost {
	daemonId: string;
	text: string;
}

/** Enabled hosts that are not connected: the selector cannot pick them. */
export function unreachableHosts(hosts: readonly HostView[]): UnreachableHost[] {
	return hosts
		.filter((h) => h.enabled && !isHostConnected(h))
		.map((h) => {
			const status = hostStatus(h);
			const why =
				h.state?.state === "mismatch" && status.detail !== undefined ? ` ${status.detail}` : "";
			return {
				daemonId: h.daemonId,
				text: `${h.name}: ${status.label}. Its trusted folders cannot be shown.${why}`,
			};
		});
}
