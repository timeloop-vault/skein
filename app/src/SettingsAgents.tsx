// Settings → agent defaults and the context limit (#1039), on the shared
// card/row pieces (#1037).

import { useState } from "react";
import { kindHasAgents } from "./agents.ts";
import { ContextLimitsEditor } from "./ContextLimitsEditor.tsx";
import { ContextThresholdField } from "./ContextThresholdField.tsx";
import { HChip, NO_REVIEW_TOOLS_TITLE, useAgentListing } from "./components.tsx";
import type { DaemonId } from "./daemonKeys.ts";
import { HARNESS_KINDS, HARNESS_ORDER } from "./data.tsx";
import { type DefaultAgents, defaultAgentFor } from "./prefs.ts";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import type { HarnessKind, SpawnSettings } from "./types.ts";
import "./Settings.css";
import "./SettingsAgents.css";

/** One kind's default-agent row. Its own component so each kind runs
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
	const id = `sk-default-agent-${kind}`;
	return (
		<SettingsRow
			label={
				<>
					<HChip kind={kind} /> {HARNESS_KINDS[kind].name}
				</>
			}
			htmlFor={id}
			help={
				note ? <span className={`sk-default-agent-note ${note.cls}`}>{note.text}</span> : undefined
			}
			control={
				<select
					id={id}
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
			}
		/>
	);
};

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
		<>
			{saveError && (
				<div className="sk-env-banner sk-env-err">Couldn't save the default agent: {saveError}</div>
			)}
			<SettingsCard heading="Default agent per harness kind">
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
			</SettingsCard>
		</>
	);
};

/** The "Context limit" card: the default threshold and per-agent limits. */
export const ContextSettings = ({
	spawnSettings,
	onSpawnSettings,
}: {
	spawnSettings: SpawnSettings | null;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => (
	<SettingsCard heading="Context limit">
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
	</SettingsCard>
);
