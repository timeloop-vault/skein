// invoke wrappers for the daemon's harness argv commands (#730). The argv
// itself is built in crates/skein-daemon/src/harness_argv/; the frontend
// only asks. Results are the daemon's; nothing is merged back client-side.

import { invoke } from "@tauri-apps/api/core";
import type { DaemonId } from "./daemonKeys.ts";
import type { HarnessKind, RemoteSpec } from "./types.ts";

export interface FreshCmdInput {
	kind: HarnessKind;
	sessionId?: string;
	/** A brand-new harness: mint a Claude session id when none is given AND
	 *  default the Hermes profile to Skein's own. Absent/false (repoint) passes
	 *  `sessionId` and `hermesProfile` through as given. */
	newHarness?: boolean;
	agent?: string;
	remote?: RemoteSpec;
	hermesProfile?: string;
}

export interface FreshCmdResult {
	/** Empty for kinds without a process (files/design) or an unusable remote. */
	cmd: string[];
	sessionId: string | null;
	hermesProfile: string | null;
}

export type FreshCmdFn = (input: FreshCmdInput, daemon: DaemonId) => Promise<FreshCmdResult>;

/** The argv is built by the daemon the harness will run on (#986): its
 *  CLIs, its home, its settings. */
export const harnessFreshCmd: FreshCmdFn = (input, daemon) =>
	invoke<FreshCmdResult>("harness_fresh_cmd", { daemon, input });
