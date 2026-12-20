// The workspace root of a remote host (#990), for asking it about agents: the
// daemon allows `list_harness_agents` for a remote client under that root.

import { useEffect, useState } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { listWorkspaces, type WorkspaceList } from "./workspaces.ts";

export type HostWorkspaceRoot =
	/** No remote host is the target: nothing to ask. */
	| { kind: "na" }
	| { kind: "loading" }
	| { kind: "root"; root: string }
	/** The host runs without a workspace root. */
	| { kind: "none" }
	| { kind: "error"; message: string };

/** The state a finished `workspaces_list` stands for. */
export function rootState(list: WorkspaceList): HostWorkspaceRoot {
	return list.root ? { kind: "root", root: list.root } : { kind: "none" };
}

/** The state a failed `workspaces_list` stands for. */
export function rootError(err: unknown): HostWorkspaceRoot {
	return { kind: "error", message: err instanceof Error ? err.message : String(err) };
}

/** Which state to show for `daemon` given the last answer: an answer for a
 *  different daemon is stale and reads as loading. */
export function rootFor(
	daemon: DaemonId | null,
	answer: { daemon: DaemonId; state: HostWorkspaceRoot } | null,
): HostWorkspaceRoot {
	if (daemon === null) return { kind: "na" };
	return answer !== null && answer.daemon === daemon ? answer.state : { kind: "loading" };
}

export function useHostWorkspaceRoot(daemon: DaemonId | null): HostWorkspaceRoot {
	const [answer, setAnswer] = useState<{ daemon: DaemonId; state: HostWorkspaceRoot } | null>(null);
	useEffect(() => {
		if (daemon === null) return;
		let live = true;
		listWorkspaces(daemon).then(
			(list) => {
				if (live) setAnswer({ daemon, state: rootState(list) });
			},
			(err: unknown) => {
				if (live) setAnswer({ daemon, state: rootError(err) });
			},
		);
		return () => {
			live = false;
		};
	}, [daemon]);
	return rootFor(daemon, answer);
}
