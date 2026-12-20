// The daemon-backed Settings panels (#987): default agents, context limits,
// the context nudge and Shell & environment. With no enabled remote host this
// renders the panels exactly as before, on the local daemon's App-level state.
// With one, a host selector sits on top and the panels follow it. Marking: a
// "Settings for <name>" line at the top of the group plus an accent edge while
// a remote host is the target (simpler than tagging every panel heading).
//
// Switching target remounts the panels (`key`), which drops every panel-local
// draft, so one host's half-edited form can never be saved to another.

import { useEffect, useState } from "react";
import { ContextNudgeRow } from "../ContextNudgeRow.tsx";
import type { DaemonId } from "../daemonKeys.ts";
import type { DefaultAgents } from "../prefs.ts";
import { AgentSettings } from "../SettingsAgents.tsx";
import { SpawnEnvPanel } from "../SpawnEnvPanel.tsx";
import type { HarnessKind, SpawnSettings } from "../types.ts";
import { SettingsHostSelect } from "./SettingsHostSelect.tsx";
import { SettingsDaemonContext } from "./settingsDaemon.ts";
import { effectiveTarget, showHostSelect, targetName } from "./settingsTarget.ts";
import type { HostView } from "./types.ts";
import { useHostWorkspaceRoot } from "./useHostWorkspaceRoot.ts";
import { useRemoteSettings } from "./useRemoteSettings.ts";
import "./SettingsHosts.css";
import "./SettingsHostSelect.css";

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

export const SettingsDaemonGroup = ({
	local,
	hosts,
	envBanner,
	onEnvDirtyChange,
}: {
	hosts: readonly HostView[];
	local: LocalDaemonSettings;
	/** Rendered at the top of Shell & environment (the unsaved-changes warning). */
	envBanner: React.ReactNode;
	onEnvDirtyChange: (dirty: boolean) => void;
}) => {
	const [selected, setSelected] = useState<string | null>(null);
	// Unsaved Shell & environment edits: the selector is locked meanwhile, since
	// switching target remounts the panels and would drop them.
	const [envDirty, setEnvDirty] = useState(false);
	const target = showHostSelect(hosts) ? effectiveTarget(hosts, selected) : null;
	// A target that vanished under a dirty panel unmounts it without a report.
	// biome-ignore lint/correctness/useExhaustiveDependencies: reset on a target change only
	useEffect(() => {
		setEnvDirty(false);
		onEnvDirtyChange(false);
	}, [target]);
	const reportDirty = (dirty: boolean): void => {
		setEnvDirty(dirty);
		onEnvDirtyChange(dirty);
	};
	// Host ids are the daemons' UUIDs, as the hosts store got them from the shell.
	const daemon = target === null ? null : (target as DaemonId);
	const remote = useRemoteSettings(daemon);
	const hostRoot = useHostWorkspaceRoot(daemon);

	const withSelect = showHostSelect(hosts);

	let body: React.ReactNode;
	if (daemon === null) {
		body = (
			<Panels
				spawnSettings={local.spawnSettings}
				degraded={local.spawnDegraded}
				settingsPath={local.spawnSettingsPath}
				onSave={local.onSpawnSettings}
				defaultAgents={local.defaultAgents}
				onDefaultAgent={local.onDefaultAgent}
				agentCwd={local.agentCwd}
				envBanner={envBanner}
				onEnvDirtyChange={reportDirty}
			/>
		);
	} else if (remote.view.status === "ready") {
		const { payload } = remote.view;
		body = (
			<SettingsDaemonContext.Provider value={{ daemon, settings: payload.settings }}>
				<Panels
					daemon={daemon}
					spawnSettings={payload.settings}
					degraded={payload.degraded}
					settingsPath={payload.settingsPath}
					onSave={remote.save}
					defaultAgents={remote.defaultAgents}
					onDefaultAgent={remote.setDefaultAgent}
					// The local active room's folder means nothing on another machine.
					agentCwd={hostRoot.kind === "root" ? hostRoot.root : ""}
					{...(hostRoot.kind === "none"
						? { noFolderNote: "no workspace root on this host, so its agents cannot be listed." }
						: {})}
					envBanner={envBanner}
					onEnvDirtyChange={reportDirty}
				/>
			</SettingsDaemonContext.Provider>
		);
	} else if (remote.view.status === "error") {
		body = (
			<div className="sk-hosts-error" role="alert">
				Could not load {targetName(hosts, target)}'s settings: {remote.view.message}
			</div>
		);
	} else {
		body = <div className="sk-help">Loading {targetName(hosts, target)}'s settings…</div>;
	}

	// The key drops every panel's drafts when the target changes.
	const panels = <div key={target ?? "local"}>{body}</div>;
	// No remote host enabled: today's Settings, no wrapper, no selector.
	if (!withSelect) return panels;
	return (
		<div className={`sk-host-group${daemon === null ? "" : " remote"}`}>
			<SettingsHostSelect
				hosts={hosts}
				selected={target}
				onSelect={setSelected}
				lockedReason={envDirty ? "Save or revert your changes to switch." : null}
			/>
			{panels}
		</div>
	);
};

const Panels = ({
	daemon,
	spawnSettings,
	degraded,
	settingsPath,
	onSave,
	defaultAgents,
	onDefaultAgent,
	agentCwd,
	noFolderNote,
	envBanner,
	onEnvDirtyChange,
}: {
	noFolderNote?: string;
	daemon?: DaemonId;
	spawnSettings: SpawnSettings | null;
	degraded: string | null;
	settingsPath: string;
	onSave: (next: SpawnSettings) => Promise<void>;
	defaultAgents: DefaultAgents;
	onDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
	agentCwd: string;
	envBanner: React.ReactNode;
	onEnvDirtyChange: (dirty: boolean) => void;
}) => (
	<>
		<AgentSettings
			defaultAgents={defaultAgents}
			onDefaultAgent={onDefaultAgent}
			agentCwd={agentCwd}
			{...(daemon ? { daemon } : {})}
			{...(noFolderNote ? { noFolderNote } : {})}
			spawnSettings={spawnSettings}
			onSpawnSettings={onSave}
		/>

		<div className="sk-field">
			<label>Automatic nudges</label>
			<ContextNudgeRow onSpawnSettings={onSave} />
		</div>

		<div className="sk-field">
			<label>Shell &amp; environment</label>
			{envBanner}
			<SpawnEnvPanel
				settings={spawnSettings}
				degraded={degraded}
				settingsPath={settingsPath}
				onSave={onSave}
				onDirtyChange={onEnvDirtyChange}
			/>
		</div>
	</>
);
