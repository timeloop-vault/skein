// The host picker's options as a hook (#990). Reads the app's host list and
// presence, asks each live enabled host for its workspace root, and leaves
// every decision to `buildHostOptions`.

import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { hostsStore } from "../hosts/appHostsStore.ts";
import { hostPresence } from "../hosts/hostPresence.ts";
import { hostOs } from "../hosts/hostsModel.ts";
import { listWorkspaces } from "../hosts/workspaces.ts";
import {
	buildHostOptions,
	type HostOption,
	type HostWorkspace,
	type PairedHostInput,
} from "./hostOptions.ts";

const messageOf = (e: unknown): string =>
	(e instanceof Error ? e.message : String(e)).trim() || "could not read the workspace root";

export function useHostOptions(local: DaemonId | null): HostOption[] {
	const { hosts } = useSyncExternalStore(hostsStore.subscribe, hostsStore.getSnapshot);
	const [answers, setAnswers] = useState<ReadonlyMap<DaemonId, HostWorkspace>>(new Map());

	const paired = useMemo<PairedHostInput[]>(
		() =>
			hosts
				.filter((h) => h.enabled)
				.map((h) => {
					const os = hostOs(h);
					return {
						daemon: h.daemonId as DaemonId,
						name: h.name,
						live: hostPresence(h).kind === "live",
						...(os ? { os } : {}),
					};
				}),
		[hosts],
	);
	// Changes only when the set of live hosts does, so a re-live host asks again.
	const liveKey = paired
		.filter((h) => h.live)
		.map((h) => h.daemon)
		.join("\n");

	useEffect(() => {
		let current = true;
		const live = liveKey === "" ? [] : (liveKey.split("\n") as DaemonId[]);
		setAnswers((prev) => {
			const next = new Map<DaemonId, HostWorkspace>();
			for (const d of live) next.set(d, { kind: "loading" });
			return next.size === 0 && prev.size === 0 ? prev : next;
		});
		for (const d of live) {
			const put = (w: HostWorkspace): void => {
				if (!current) return;
				setAnswers((prev) => new Map(prev).set(d, w));
			};
			try {
				listWorkspaces(d).then(
					(list) => put(list.root === null ? { kind: "none" } : { kind: "root", root: list.root }),
					(e: unknown) => put({ kind: "error", message: messageOf(e) }),
				);
			} catch (e) {
				put({ kind: "error", message: messageOf(e) });
			}
		}
		return () => {
			current = false;
		};
	}, [liveKey]);

	return useMemo(
		() => buildHostOptions({ local, hosts: paired, workspaces: answers }),
		[local, paired, answers],
	);
}
