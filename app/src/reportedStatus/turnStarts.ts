// When each harness last started a turn, as this webview saw it (#913). The
// staleness input for a reported status: a report is hidden once any harness
// in the room started a turn after it. Lazily subscribes to the phase
// mirror's transitions; a turn that started before the app attached is not
// known, same as the Control Center.

import { isTurnStart } from "../controlCenter/model.ts";
import type { HarnessKey } from "../daemonKeys.ts";
import { harnessActivity } from "../harnessActivity.ts";

const starts = new Map<HarnessKey, number>();
const subscribers = new Set<() => void>();
let started = false;
let version = 0;

function start(): void {
	if (started) return;
	started = true;
	harnessActivity.subscribeTransitions((key, from, to) => {
		if (!isTurnStart(from, to)) return;
		starts.set(key, Date.now());
		version++;
		for (const fn of [...subscribers]) fn();
	});
}

export const turnStarts = {
	get(harnessId: HarnessKey): number | null {
		start();
		return starts.get(harnessId) ?? null;
	},
	/// Bumps on every recorded turn start (a snapshot for useSyncExternalStore).
	version(): number {
		start();
		return version;
	},
	subscribe(fn: () => void): () => void {
		start();
		subscribers.add(fn);
		return () => {
			subscribers.delete(fn);
		};
	},
};
