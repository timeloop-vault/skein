// The Settings Status page's data and row texts (#1042). Pure apart from
// `fetchStatus`, which asks the chosen daemon (no `daemon` = the local one).

import { invoke } from "@tauri-apps/api/core";
import type { DaemonStatus } from "../quitDaemon.ts";

/// Mirror of `agent_api::state::AgentApiStatus` (#213).
export interface AgentApiStatus {
	/** The bound port, or null when the listener never came up. */
	port: number | null;
	error: string | null;
}

/** One request's outcome: the value, or why it failed. */
export type Part<T> = { ok: true; value: T } | { ok: false; error: string };

export interface StatusData {
	status: Part<DaemonStatus>;
	agentApi: Part<AgentApiStatus>;
}

export const REFRESH_MS = 5_000;

const message = (err: unknown): string => (err instanceof Error ? err.message : String(err));

async function part<T>(p: Promise<T>): Promise<Part<T>> {
	try {
		return { ok: true, value: await p };
	} catch (err: unknown) {
		return { ok: false, error: message(err) };
	}
}

/** Both requests, each settled on its own so one failing hides nothing. */
export async function fetchStatus(daemon: string | undefined): Promise<StatusData> {
	const args = daemon === undefined ? {} : { daemon };
	const [status, agentApi] = await Promise.all([
		part(invoke<DaemonStatus>("daemon_status", args)),
		part(invoke<AgentApiStatus>("agent_api_status", args)),
	]);
	return { status, agentApi };
}

/** The `daemon` argument for a target key: nothing for the local daemon. */
export function daemonArg(targetKey: string): string | undefined {
	return targetKey === "local" ? undefined : targetKey;
}

export interface RowText {
	/** The value shown in the control. */
	value: string;
	/** Present when the row failed or the agent API is down. */
	error?: string;
	/** Agent API only: listening or not. */
	up?: boolean;
}

export function hostNameRow(p: Part<DaemonStatus>): RowText {
	if (!p.ok) return { value: "—", error: p.error };
	return { value: p.value.hostName?.trim() || "—" };
}

export function agentApiRow(p: Part<AgentApiStatus>): RowText {
	// The daemon did not answer: the API's state is unknown, not down.
	if (!p.ok) return { value: "—", error: p.error };
	if (p.value.port != null) return { value: "listening", up: true };
	return { value: "down", up: false, error: p.value.error ?? "unknown reason" };
}

export function runningRow(p: Part<DaemonStatus>): RowText {
	if (!p.ok) return { value: "—", error: p.error };
	return { value: String(p.value.running.length) };
}
