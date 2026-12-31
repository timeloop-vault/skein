// The options of the New room host picker (#990). Pure: no React, no Tauri.

import type { DaemonId } from "../daemonKeys.ts";
import type { HostOs } from "../daemonState.ts";

export type HostWorkspace =
	| { kind: "loading" }
	| { kind: "root"; root: string }
	| { kind: "none" }
	| { kind: "error"; message: string };

export interface HostOption {
	daemon: DaemonId;
	label: string;
	isLocal: boolean;
	disabled: boolean;
	reason?: string;
	root?: string;
	/** The host's system; absent when it did not say. */
	os?: HostOs;
}

export interface PairedHostInput {
	daemon: DaemonId;
	name: string;
	/** Connected right now (the presence model says `live`). */
	live: boolean;
	os?: HostOs;
}

export interface HostOptionsInput {
	local: DaemonId | null;
	/** Enabled paired hosts only, in host-list order. */
	hosts: PairedHostInput[];
	workspaces: ReadonlyMap<DaemonId, HostWorkspace>;
}

export const LOCAL_LABEL = "This computer";
export const NOT_CONNECTED = "not connected";
export const NO_ROOT_REASON = "no workspace root on this host";
export const CHECKING = "checking…";

function remoteOption(h: PairedHostInput, ws: HostWorkspace | undefined): HostOption {
	const base = { daemon: h.daemon, label: h.name, isLocal: false };
	if (!h.live) return { ...base, disabled: true, reason: NOT_CONNECTED };
	if (ws === undefined || ws.kind === "loading") {
		return { ...base, disabled: true, reason: CHECKING };
	}
	switch (ws.kind) {
		case "none":
			return { ...base, disabled: true, reason: NO_ROOT_REASON };
		case "error":
			return { ...base, disabled: true, reason: ws.message };
		case "root":
			return { ...base, disabled: false, root: ws.root, ...(h.os ? { os: h.os } : {}) };
	}
}

export function buildHostOptions(input: HostOptionsInput): HostOption[] {
	const out: HostOption[] = [];
	if (input.local !== null) {
		out.push({ daemon: input.local, label: LOCAL_LABEL, isLocal: true, disabled: false });
	}
	for (const h of input.hosts) {
		if (h.daemon === input.local) continue;
		out.push(remoteOption(h, input.workspaces.get(h.daemon)));
	}
	return out;
}

/** The picker shows only when there is a host beyond this computer. */
export function showHostPicker(options: HostOption[]): boolean {
	return options.some((o) => !o.isLocal);
}
