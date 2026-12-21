// Which daemon the daemon-backed Settings panels talk to (#987). Pure: the
// selector's options and the effective target. The selection itself is
// dialog-local state: `null` = this computer, else a host's daemon id.

import { hostStatus } from "./hostsModel.ts";
import type { HostView } from "./types.ts";

export const LOCAL_LABEL = "This computer";

export interface TargetOption {
	/** `null` = the local daemon. */
	daemonId: string | null;
	label: string;
	disabled: boolean;
	/** Short why, set when `disabled`. */
	reason?: string;
}

/** The selector is only worth showing when a remote host could be picked. */
export function showHostSelect(hosts: readonly HostView[]): boolean {
	return hosts.some((h) => h.enabled);
}

function isConnected(h: HostView): boolean {
	return h.enabled && h.state?.state === "connected";
}

/** Local first, then every enabled host in list order. A host that is not
 *  connected stays listed but disabled, with the status label as the reason. */
export function targetOptions(hosts: readonly HostView[]): TargetOption[] {
	const out: TargetOption[] = [{ daemonId: null, label: LOCAL_LABEL, disabled: false }];
	for (const h of hosts) {
		if (!h.enabled) continue;
		if (isConnected(h)) {
			out.push({ daemonId: h.daemonId, label: h.name, disabled: false });
		} else {
			out.push({
				daemonId: h.daemonId,
				label: h.name,
				disabled: true,
				reason: hostStatus(h).label.toLowerCase(),
			});
		}
	}
	return out;
}

/** The daemon the panels use: the selection while that host is still enabled
 *  and connected, else the local one (`null`). */
export function effectiveTarget(
	hosts: readonly HostView[],
	selected: string | null,
): string | null {
	if (selected === null) return null;
	const h = hosts.find((x) => x.daemonId === selected);
	return h !== undefined && isConnected(h) ? selected : null;
}

/** The display name of a target. */
export function targetName(hosts: readonly HostView[], target: string | null): string {
	if (target === null) return LOCAL_LABEL;
	return hosts.find((h) => h.daemonId === target)?.name ?? LOCAL_LABEL;
}
