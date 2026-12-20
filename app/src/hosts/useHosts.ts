// State of the Settings > Hosts section (#987): the host list from the shell.
// Since #989 the list lives in `hostsStore`, shared with the rooms store; this
// hook reads it and adds the commands.

import { useCallback, useSyncExternalStore } from "react";
import { hostsPair, hostsRemove, hostsRetry, hostsSetEnabled } from "./api.ts";
import { hostsStore } from "./appHostsStore.ts";
import type { HostView, PairArgs } from "./types.ts";

export function useHosts() {
	const { hosts, loadError } = useSyncExternalStore(hostsStore.subscribe, hostsStore.getSnapshot);

	// Each command rejects with a HostError; the caller shows `hostErrorText`.
	const pair = useCallback(async (args: PairArgs): Promise<HostView> => {
		const h = await hostsPair(args);
		hostsStore.upsert(h);
		return h;
	}, []);

	const setEnabled = useCallback(async (daemonId: string, enabled: boolean): Promise<void> => {
		hostsStore.upsert(await hostsSetEnabled(daemonId, enabled));
	}, []);

	const remove = useCallback(async (daemonId: string): Promise<void> => {
		await hostsRemove(daemonId);
		hostsStore.remove(daemonId);
	}, []);

	const retry = useCallback((daemonId: string): Promise<void> => hostsRetry(daemonId), []);

	return { hosts, loadError, pair, setEnabled, remove, retry };
}
