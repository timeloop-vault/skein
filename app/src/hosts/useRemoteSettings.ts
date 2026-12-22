// The settings of ONE remote daemon, for the daemon-backed Settings panels
// (#987). Never touches the App-level local state or the module stores that
// mirror the local daemon (envProfileStore, context*Store): a remote value is
// only ever held here, tagged with the daemon it came from.

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import type { DefaultAgents } from "../prefs.ts";
import type { HarnessKind, SpawnSettings, SpawnSettingsPayload } from "../types.ts";
import {
	applySaved,
	defaultAgentsOf,
	type RemoteSettingsState,
	type RemoteSettingsView,
	remoteSettingsView,
	withDaemon,
	withDefaultAgents,
} from "./remoteSettingsModel.ts";

const messageOf = (e: unknown): string => (e instanceof Error ? e.message : String(e));

export interface RemoteSettings {
	view: RemoteSettingsView;
	defaultAgents: DefaultAgents;
	save: (next: SpawnSettings) => Promise<void>;
	/** Resolves to null on success, else the message to show. */
	setDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
}

/** `daemon` null = no remote target: nothing is loaded. Reloads on a change. */
export function useRemoteSettings(daemon: DaemonId | null): RemoteSettings {
	const [state, setState] = useState<RemoteSettingsState | null>(null);

	useEffect(() => {
		if (daemon === null) return undefined;
		let live = true;
		invoke<SpawnSettingsPayload>("spawn_settings_load", withDaemon(daemon))
			.then((payload) => {
				if (live) setState({ daemon, payload, error: null });
			})
			.catch((e: unknown) => {
				if (live) setState({ daemon, payload: null, error: messageOf(e) });
			});
		return () => {
			live = false;
		};
	}, [daemon]);

	// A result is tagged with the daemon it was asked of, so one that lands
	// after the selection moved is never shown, nor may it replace what is.
	const target = useRef(daemon);
	target.current = daemon;
	const save = useCallback(
		async (next: SpawnSettings): Promise<void> => {
			if (daemon === null) throw new Error("no host selected");
			const payload = await invoke<SpawnSettingsPayload>(
				"spawn_settings_save",
				withDaemon(daemon, { settings: next }),
			);
			setState((cur) => applySaved(cur, { daemon, payload, error: null }, target.current));
		},
		[daemon],
	);

	const setDefaultAgent = useCallback(
		async (kind: HarnessKind, agent: string | undefined): Promise<string | null> => {
			if (daemon === null) return "no host selected";
			try {
				const map = await invoke<DefaultAgents>(
					"default_agent_set",
					withDaemon(daemon, { kind, agent: agent ?? null }),
				);
				setState((cur) =>
					cur?.daemon === daemon && cur.payload !== null
						? { ...cur, payload: withDefaultAgents(cur.payload, map) }
						: cur,
				);
				return null;
			} catch (e) {
				return messageOf(e);
			}
		},
		[daemon],
	);

	const view: RemoteSettingsView =
		daemon === null ? { status: "loading" } : remoteSettingsView(state, daemon);
	return {
		view,
		defaultAgents: defaultAgentsOf(view.status === "ready" ? view.payload : null),
		save,
		setDefaultAgent,
	};
}
