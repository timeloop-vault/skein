// The daemon the daemon-group Settings pages talk to (#1036). The dialog calls
// `useDaemonTarget` once and provides the value; each page reads it through
// `DaemonPage`.

import {
	createContext,
	useCallback,
	useContext,
	useEffect,
	useState,
	useSyncExternalStore,
} from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { daemonStateStore } from "../daemonStateMirror.ts";
import { buildOf } from "../hosts/hostVersion.ts";
import { NO_ROOT_CLI, NO_ROOT_FIX } from "../hosts/noRootText.ts";
import { SettingsDaemonContext } from "../hosts/settingsDaemon.ts";
import { effectiveTarget, showHostSelect, targetName } from "../hosts/settingsTarget.ts";
import type { HostView } from "../hosts/types.ts";
import { useHostWorkspaceRoot } from "../hosts/useHostWorkspaceRoot.ts";
import { useRemoteSettings } from "../hosts/useRemoteSettings.ts";
import type { DefaultAgents } from "../prefs.ts";
import type { HarnessKind, SpawnSettings } from "../types.ts";

/** The local daemon's values and setters (App-level state). */
export interface LocalDaemonSettings {
	spawnSettings: SpawnSettings | null;
	spawnDegraded: string | null;
	spawnSettingsPath: string;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
	defaultAgents: DefaultAgents;
	onDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
	/** The active room's folder, for the agent lists (local daemon only). */
	agentCwd: string;
}

export interface DaemonReady {
	status: "ready";
	/** Set for a remote daemon only. */
	daemon?: DaemonId;
	spawnSettings: SpawnSettings | null;
	degraded: string | null;
	settingsPath: string;
	onSave: (next: SpawnSettings) => Promise<void>;
	defaultAgents: DefaultAgents;
	onDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
	agentCwd: string;
	noFolderNote?: string;
}

export type DaemonView =
	| DaemonReady
	| { status: "loading"; message?: string }
	| { status: "error"; message?: string };

export interface DaemonTargetValue {
	/** `target ?? "local"`: changes when the target does. */
	targetKey: string;
	targetName: string;
	/** Every paired host, for pages that must name the unreachable ones. */
	hosts: readonly HostView[];
	/** The target daemon's skeind build; null when it is not connected. */
	targetBuild: string | null;
	view: DaemonView;
	reportEnvDirty: (dirty: boolean) => void;
}

export interface DaemonTarget {
	/** The host selector is worth showing. */
	withSelect: boolean;
	/** The remote daemon id, or null for the local one. */
	target: string | null;
	setSelected: (id: string | null) => void;
	/** Unsaved Environment edits (lock the selector meanwhile). */
	envDirty: boolean;
	value: DaemonTargetValue;
}

export const DaemonTargetContext = createContext<DaemonTargetValue | null>(null);

export function useDaemonTarget(
	hosts: readonly HostView[],
	local: LocalDaemonSettings,
): DaemonTarget {
	const [selected, setSelected] = useState<string | null>(null);
	const [envDirty, setEnvDirty] = useState(false);
	const withSelect = showHostSelect(hosts);
	const target = withSelect ? effectiveTarget(hosts, selected) : null;
	// A target that vanished under a dirty panel unmounts it without a report.
	// biome-ignore lint/correctness/useExhaustiveDependencies: reset on a target change only
	useEffect(() => {
		setEnvDirty(false);
	}, [target]);
	const reportEnvDirty = useCallback((dirty: boolean): void => setEnvDirty(dirty), []);
	// Host ids are the daemons' UUIDs, as the hosts store got them from the shell.
	const daemon = target === null ? null : (target as DaemonId);
	const remote = useRemoteSettings(daemon);
	const hostRoot = useHostWorkspaceRoot(daemon);
	const localState = useSyncExternalStore(
		daemonStateStore.subscribe,
		daemonStateStore.getSnapshot,
	).state;
	const targetState =
		target === null ? localState : (hosts.find((h) => h.daemonId === target)?.state ?? null);

	let view: DaemonView;
	if (daemon === null) {
		view = {
			status: "ready",
			spawnSettings: local.spawnSettings,
			degraded: local.spawnDegraded,
			settingsPath: local.spawnSettingsPath,
			onSave: local.onSpawnSettings,
			defaultAgents: local.defaultAgents,
			onDefaultAgent: local.onDefaultAgent,
			agentCwd: local.agentCwd,
		};
	} else if (remote.view.status === "ready") {
		const { payload } = remote.view;
		view = {
			status: "ready",
			daemon,
			spawnSettings: payload.settings,
			degraded: payload.degraded,
			settingsPath: payload.settingsPath,
			onSave: remote.save,
			defaultAgents: remote.defaultAgents,
			onDefaultAgent: remote.setDefaultAgent,
			// The local active room's folder means nothing on another machine.
			agentCwd: hostRoot.kind === "root" ? hostRoot.root : "",
			...(hostRoot.kind === "none"
				? {
						noFolderNote: `no workspace root on this host, so its agents cannot be listed. ${NO_ROOT_FIX} ${NO_ROOT_CLI}`,
					}
				: {}),
		};
	} else if (remote.view.status === "error") {
		view = { status: "error", message: remote.view.message };
	} else {
		view = { status: "loading" };
	}

	return {
		withSelect,
		target,
		setSelected,
		envDirty,
		value: {
			targetKey: target ?? "local",
			targetName: targetName(hosts, target),
			hosts,
			targetBuild: buildOf(targetState),
			view,
			reportEnvDirty,
		},
	};
}

/** Wraps a daemon page: loading and error states, a remount on target change
 *  (drops drafts), and the remote-daemon context for the parts that read it. */
export const DaemonPage = ({
	children,
}: {
	children: (view: DaemonReady, reportEnvDirty: (dirty: boolean) => void) => React.ReactNode;
}) => {
	const ctx = useContext(DaemonTargetContext);
	if (ctx === null) throw new Error("DaemonPage outside DaemonTargetContext");
	const { view, targetName: name, targetKey, reportEnvDirty } = ctx;
	let body: React.ReactNode;
	if (view.status === "error") {
		body = (
			<div className="sk-hosts-error" role="alert">
				Could not load {name}'s settings: {view.message}
			</div>
		);
	} else if (view.status === "loading") {
		body = <div className="sk-help">Loading {name}'s settings…</div>;
	} else if (view.daemon !== undefined) {
		body = (
			<SettingsDaemonContext.Provider value={{ daemon: view.daemon, settings: view.spawnSettings }}>
				{children(view, reportEnvDirty)}
			</SettingsDaemonContext.Provider>
		);
	} else {
		body = children(view, reportEnvDirty);
	}
	return <div key={targetKey}>{body}</div>;
};
