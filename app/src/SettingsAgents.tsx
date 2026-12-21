// Settings → agent defaults and the worktree branch template.

import { useState } from "react";
import { kindHasAgents } from "./agents.ts";
import { ContextLimitsEditor } from "./ContextLimitsEditor.tsx";
import { ContextThresholdField } from "./ContextThresholdField.tsx";
import { HChip, NO_REVIEW_TOOLS_TITLE, useAgentListing } from "./components.tsx";
import type { DaemonId } from "./daemonKeys.ts";
import { HARNESS_KINDS, HARNESS_ORDER } from "./data.tsx";
import { type DefaultAgents, defaultAgentFor } from "./prefs.ts";
import type { HarnessKind, SpawnSettings } from "./types.ts";
import "./Settings.css";

/** One kind's default-agent field. Its own component so each kind runs
 *  its own `useAgentListing` probe. */
const DefaultAgentField = ({
	kind,
	cwd,
	daemon,
	noFolderNote,
	value,
	onChange,
}: {
	kind: HarnessKind;
	cwd: string;
	daemon?: DaemonId;
	noFolderNote?: string;
	value: string | undefined;
	onChange: (agent: string | undefined) => void;
}) => {
	const listing = useAgentListing(kind, cwd, undefined, daemon);
	const listed = listing?.agents.some((a) => a.name === value) ?? false;
	// Same rule as New room: only an authoritative list proves a name gone.
	const missing = value !== undefined && listing !== null && listing.degraded === null && !listed;
	const picked = value ? listing?.agents.find((a) => a.name === value) : undefined;
	const note = missing
		? {
				cls: "err",
				text: `${HARNESS_KINDS[kind].name} does not offer "${value}" in this folder. New harnesses fall back to the tool default until you pick another.`,
			}
		: picked && !picked.allowsReviewTools
			? { cls: "warn", text: NO_REVIEW_TOOLS_TITLE }
			: listing?.degraded
				? {
						cls: "warn",
						text: `This list may be incomplete — ${cwd === "" && noFolderNote ? noFolderNote : listing.degraded}`,
					}
				: null;
	return (
		<div className="sk-default-agent">
			<label htmlFor={`sk-default-agent-${kind}`}>
				<HChip kind={kind} /> {HARNESS_KINDS[kind].name}
			</label>
			<select
				id={`sk-default-agent-${kind}`}
				className="sk-select"
				value={value ?? ""}
				onChange={(e) => onChange(e.target.value || undefined)}
			>
				<option value="">(tool default) — no agent named</option>
				{/* The stored name always renders, even before the list lands
				    or after it stops being offered, so the field shows what it
				    is set to instead of sliding to (tool default). */}
				{value !== undefined && !listed && (
					<option value={value}>
						{value}
						{missing ? " — not found" : ""}
					</option>
				)}
				{(listing?.agents ?? []).map((a) => (
					<option key={a.name} value={a.name}>
						{a.name}
						{a.allowsReviewTools ? "" : "  ⚠ no review tools"}
					</option>
				))}
			</select>
			{note && <div className={`sk-default-agent-note ${note.cls}`}>{note.text}</div>}
		</div>
	);
};

/** The worktree branch template: a client-local pref, not a daemon setting. */
export const BranchTemplateSettings = ({
	branchTemplate,
	onBranchTemplate,
}: {
	branchTemplate: string;
	onBranchTemplate: (v: string) => void;
}) => (
	<div className="sk-field">
		<label htmlFor="sk-branch-template">Branch template</label>
		<div className="sk-help">
			{"{slug}"} is the task; a folder remembers the last prefix you used.
		</div>
		<input
			id="sk-branch-template"
			className="sk-input"
			value={branchTemplate}
			onChange={(e) => onBranchTemplate(e.target.value)}
		/>
	</div>
);

/** Default agents only (#1036). `daemon` names a remote daemon (#987); absent = the local one. */
export const DefaultAgentsSettings = ({
	defaultAgents,
	onDefaultAgent,
	agentCwd,
	daemon,
	noFolderNote,
}: {
	defaultAgents: DefaultAgents;
	onDefaultAgent: (kind: HarnessKind, agent: string | undefined) => Promise<string | null>;
	agentCwd: string;
	daemon?: DaemonId;
	/** Replaces the generic "no folder" reason while `agentCwd` is empty. */
	noFolderNote?: string;
}) => {
	// #730: a refused or failed save snaps the select back; say why.
	const [saveError, setSaveError] = useState<string | null>(null);
	return (
		<div className="sk-field">
			<label>Default agents</label>
			<div className="sk-help">
				The agent a new harness of each kind starts as. The <code>+ harness</code> picker highlights
				it, so Enter takes it, and New room fills it in unless the folder remembers its own. (tool
				default) names no agent and leaves it to the tool's own setting.
			</div>
			{saveError && (
				<div className="sk-env-banner sk-env-err">Couldn't save the default agent: {saveError}</div>
			)}
			{HARNESS_ORDER.filter(kindHasAgents).map((kind) => (
				<DefaultAgentField
					key={kind}
					kind={kind}
					cwd={agentCwd}
					{...(daemon ? { daemon } : {})}
					{...(noFolderNote ? { noFolderNote } : {})}
					value={defaultAgentFor(defaultAgents, kind)}
					onChange={(agent) => {
						setSaveError(null);
						void onDefaultAgent(kind, agent).then(setSaveError);
					}}
				/>
			))}
		</div>
	);
};

/** The context threshold and per-agent limits (#1036). */
export const ContextSettings = ({
	spawnSettings,
	onSpawnSettings,
}: {
	spawnSettings: SpawnSettings | null;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => (
	<>
		<ContextThresholdField
			value={spawnSettings?.contextThreshold}
			loaded={spawnSettings !== null}
			onSpawnSettings={onSpawnSettings}
		/>
		<ContextLimitsEditor
			value={spawnSettings?.contextLimits}
			loaded={spawnSettings !== null}
			onSpawnSettings={onSpawnSettings}
		/>
	</>
);
