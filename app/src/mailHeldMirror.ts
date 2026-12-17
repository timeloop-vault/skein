// Mirrors the daemon's held-mail set into `mailHold` (#733). The daemon owns
// the decision; this only applies `mail_held_snapshot` (`{ seq, harnessIds }`)
// and `skein://mail-held` events (`{ harnessId, held, seq }`) in an order that
// cannot lose one: events that arrive before the snapshot answer are buffered
// and the ones newer than the snapshot are replayed on top of it. The daemon
// updates the held set before it emits, and the snapshot reads its seq before
// the set, so an event at or below the snapshot seq is already in the set.
// Later events are absolute facts and safe to re-apply. An unstamped event
// (no seq, or 0) is always treated as newer.
//
// Since #986 every key names its daemon. A snapshot is one daemon's: it seeds
// and prunes only that daemon's keys, and its seq is compared only with events
// of that same daemon (the seq counters of two daemons are unrelated). Events
// of any other daemon are applied whatever the snapshot's seq.

import { type DaemonId, daemonOfHarness, type HarnessKey } from "./daemonKeys.ts";

interface MailHeldEvent {
	key: HarnessKey;
	held: boolean;
	seq?: number;
}

export function createHeldMirror(apply: (key: HarnessKey, held: boolean) => void) {
	let seeded = false;
	let buffered: MailHeldEvent[] = [];
	const held = new Set<HarnessKey>();
	const set = (key: HarnessKey, value: boolean): void => {
		if (value === held.has(key)) return;
		if (value) held.add(key);
		else held.delete(key);
		apply(key, value);
	};
	return {
		event(e: MailHeldEvent): void {
			if (!seeded) {
				buffered.push(e);
				return;
			}
			set(e.key, e.held);
		},
		/// `daemon`'s snapshot: `keys` are the harnesses it holds mail for.
		snapshot(daemon: DaemonId, keys: readonly HarnessKey[], seq = 0): void {
			const incoming = new Set(keys);
			for (const key of [...held]) {
				if (daemonOfHarness(key) === daemon && !incoming.has(key)) set(key, false);
			}
			for (const key of incoming) set(key, true);
			seeded = true;
			const replay = buffered;
			buffered = [];
			for (const e of replay) {
				const covered =
					daemonOfHarness(e.key) === daemon && e.seq !== undefined && e.seq > 0 && e.seq <= seq;
				if (!covered) set(e.key, e.held);
			}
		},
		/// A harness that no longer exists.
		forget(key: HarnessKey): void {
			held.delete(key);
		},
		/// Keys currently held, for tests.
		heldKeys(): HarnessKey[] {
			return [...held];
		},
	};
}
