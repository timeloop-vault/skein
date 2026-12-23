// The skeind version of a connected daemon, compared with this app's (#1079).
// "This app's version" is the local daemon's build: the app only connects to a
// local daemon with its own build string, and Tauri's getVersion() is a
// placeholder in dev and local builds.

import type { DaemonState } from "../daemonState.ts";
import { isHostConnected } from "./hostsModel.ts";
import type { HostView } from "./types.ts";

export type VersionOrder = "equal" | "older" | "newer" | "unknown";

const PLAIN = /^(\d+)\.(\d+)\.(\d+)$/;

/** How `host` stands to `app`. Only plain X.Y.Z versions are ordered: a
 *  prerelease or dev build is "unknown", because `skeind update` fetches the
 *  newest release, so naming it as the fix could be wrong. */
export function compareVersions(host: string, app: string): VersionOrder {
	if (host === app) return "equal";
	const h = PLAIN.exec(host);
	const a = PLAIN.exec(app);
	if (!h || !a) return "unknown";
	for (let i = 1; i <= 3; i++) {
		const d = Number(h[i]) - Number(a[i]);
		if (d !== 0) return d < 0 ? "older" : "newer";
	}
	return "equal";
}

/** The daemon's build when it is connected. */
export function buildOf(state: DaemonState | null): string | null {
	return state?.state === "connected" ? state.build : null;
}

export interface HostVersionRow {
	version: string;
	notice?: string;
	/** To run on the host. */
	command?: string;
}

/** The "skeind version" row of a host; null unless it is connected. */
export function hostVersionRow(host: HostView, appBuild: string | null): HostVersionRow | null {
	const version = isHostConnected(host) ? buildOf(host.state) : null;
	if (version === null) return null;
	if (appBuild === null) return { version };
	switch (compareVersions(version, appBuild)) {
		case "equal":
			return { version };
		case "older":
			return {
				version,
				notice: `Older than this app (${appBuild}). The host still works. To update it, run this on the host:`,
				command: "skeind update",
			};
		case "newer":
			return {
				version,
				notice: `Newer than this app (${appBuild}). The host still works. To match it, update Skein in Settings, About.`,
			};
		case "unknown":
			return { version, notice: `Differs from this app (${appBuild}). The host still works.` };
	}
}
