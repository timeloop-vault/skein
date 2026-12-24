// The folder-trust card's decisions and wording (#1120): what a report and the
// last failed answer let the user do. Pure; TrustCard.tsx renders it.

import type { BringsGroup, BringsKind, FolderTrustReport } from "./types.ts";

export const GROUP_TITLES: Record<BringsKind, string> = {
	hooks: "Hooks that run commands",
	mcpServers: "MCP servers",
	helpers: "Helper commands",
	env: "Environment variables (names only)",
	preApproved: "Pre-approved tools and folders",
	plugins: "Plugins",
	other: "Other settings",
};

/** A kind this build does not know (a newer daemon's) is an other setting. */
export const groupTitle = (kind: BringsKind): string => GROUP_TITLES[kind] ?? GROUP_TITLES.other;

/** How many were found beyond the ones listed. */
export const moreCount = (group: BringsGroup): number =>
	Math.max(0, group.total - group.items.length);

const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));

const CODED = /^([a-z][a-z_]*): ([\s\S]*)$/;

/** The `<code>` of a daemon error `<code>: <sentence>`, null when it has none. */
export const errorCode = (e: unknown): string | null => CODED.exec(errorText(e))?.[1] ?? null;

/** The line shown for a refused answer. */
export function acceptErrorLine(e: unknown): string {
	const raw = errorText(e);
	const sentence = CODED.exec(raw)?.[2] ?? raw;
	switch (errorCode(e)) {
		case "changed":
			return "The folder's settings changed since this was shown. Review the new list.";
		case "not_storable":
			return sentence;
		case "start_failed":
			return `The folder is trusted now, but the session did not start: ${sentence.replace(/\.+$/, "")}. Use Restart harness to try again.`;
		default:
			return raw;
	}
}

export const coversSentence = (coversWorktrees: boolean): string =>
	coversWorktrees
		? "Trusts this repository and every folder and worktree in it, on this host, from now on."
		: "Trusts this folder and the folders inside it, on this host, from now on.";

export interface TrustOffer {
	/** `ask`: the question with its list; `trusted`: only a start is left. */
	view: "ask" | "trusted";
	/** The yes button's label; null when there must be none. */
	accept: "Trust and start" | "Start" | null;
	/** Whether "Not now" is offered. */
	decline: boolean;
	/** What a yes covers; null when no yes is offered. */
	covers: string | null;
	/** Set when Claude's own record could not be read. */
	unreadable: string | null;
	/** Nothing to list and nothing left uninspected. */
	nothingFound: boolean;
}

/**
 * `notStorable`: an answer was once refused `not_storable`. It outlives
 * `lastCode`, which a review clears.
 */
export function trustOffer(
	report: FolderTrustReport,
	lastCode: string | null,
	notStorable = false,
): TrustOffer {
	// After `start_failed` the yes is stored: there is nothing left to answer.
	const stored = lastCode === "start_failed";
	if (report.state === "trusted") {
		return {
			view: "trusted",
			accept: stored ? null : "Start",
			decline: false,
			covers: null,
			unreadable: null,
			nothingFound: false,
		};
	}
	const refused = notStorable || lastCode === "not_storable";
	const accept = stored || refused ? null : "Trust and start";
	return {
		view: "ask",
		accept,
		decline: !stored,
		covers: accept === null ? null : coversSentence(report.coversWorktrees),
		unreadable:
			report.state === "unreadable"
				? `Claude's own record could not be read: ${report.reason ?? "no reason given"}`
				: null,
		nothingFound: report.brings.length === 0 && report.uninspected.length === 0,
	};
}
