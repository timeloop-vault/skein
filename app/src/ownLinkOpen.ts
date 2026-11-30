// #821: a click on a link in this build's own deep-link scheme inside a
// harness terminal is resolved in-app and acted on by the SAME code the
// deep-link path uses (`actOnOpenTarget` in useOpenRequests.ts), instead
// of a round trip through the OS opener.
//
// Rust parses the link (`open_request_resolve_link`, the parser the deep
// link uses) and returns the same `OpenTarget` `open_request_take` does;
// null means a link Skein does not handle, and nothing visible happens.

import { invoke } from "@tauri-apps/api/core";
import type { OpenTarget } from "./openRequest.ts";
import { isOwnSchemeLink } from "./terminalLinks.ts";

export type OpenTargetHandler = (target: OpenTarget) => Promise<void>;

let handler: OpenTargetHandler | null = null;

/** useOpenRequests registers its `actOnOpenTarget` here; null on unmount. */
export function setOpenTargetHandler(fn: OpenTargetHandler | null): void {
	handler = fn;
}

/** Who opens a clicked link: Skein itself for this build's own schemes. */
export function linkOpener(uri: string, ownSchemes: readonly string[]): "skein" | "os" {
	return isOwnSchemeLink(uri, ownSchemes) ? "skein" : "os";
}

export interface OwnLinkDeps {
	resolve: (url: string) => Promise<OpenTarget | null>;
	handler: () => OpenTargetHandler | null;
}

const realDeps: OwnLinkDeps = {
	resolve: (url) => invoke<OpenTarget | null>("open_request_resolve_link", { url }),
	handler: () => handler,
};

/** Resolve an own-scheme link and act on it. Never throws. */
export async function openOwnLink(uri: string, deps: OwnLinkDeps = realDeps): Promise<void> {
	const act = deps.handler();
	if (!act) {
		console.warn("[skein] no open-target handler yet; ignoring link:", uri);
		return;
	}
	try {
		const target = await deps.resolve(uri);
		if (!target) {
			console.info("[skein] ignoring a link Skein does not handle:", uri);
			return;
		}
		await act(target);
	} catch (err: unknown) {
		const msg = err instanceof Error ? err.message : String(err);
		console.warn("[skein] opening link failed:", uri, msg);
	}
}
