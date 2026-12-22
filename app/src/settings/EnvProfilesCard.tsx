// The Environment page's "Environment profiles" card (#1040): named env
// profiles (#615). Edits the page's draft; saving is the page's Save button.

import { useRef, useState } from "react";
import {
	addProfile,
	deleteProfile,
	profileNames,
	renameProfile,
	validateProfiles,
	withActiveProfile,
} from "../envProfiles.ts";
import type { EnvProfile, EnvProfileVar, SpawnSettings } from "../types.ts";
import { EnvAddRow, EnvListRow, EnvNameHelp, focusOnMount } from "./EnvListRow.tsx";
import { type OpenEntry, openAfterRemove, profileSummary, toggleOpen } from "./envLists.ts";
import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";
import "./EnvProfilesCard.css";

const VarRow = ({
	v,
	onChange,
	onRemove,
}: {
	v: EnvProfileVar;
	onChange: (next: EnvProfileVar) => void;
	onRemove: () => void;
}) => (
	<div className="sk-list-row">
		<input
			className="sk-input sk-env-key"
			value={v.key}
			placeholder="NAME"
			spellCheck={false}
			onChange={(e) => onChange({ ...v, key: e.target.value })}
		/>
		<input
			className="sk-input"
			value={v.unset ? "" : v.value}
			placeholder={v.unset ? "(removed)" : "value"}
			disabled={v.unset}
			spellCheck={false}
			onChange={(e) => onChange({ ...v, value: e.target.value })}
		/>
		<label className="sk-envp-unset" title="Remove this variable from the environment">
			<input
				type="checkbox"
				checked={v.unset}
				onChange={(e) => onChange({ ...v, unset: e.target.checked })}
			/>
			unset
		</label>
		<button type="button" className="sk-btn sk-list-btn" title="Remove" onClick={onRemove}>
			✕
		</button>
	</div>
);

export const EnvProfilesCard = ({
	draft,
	setDraft,
	onRename,
	onDelete,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
	/** Profile `from` was renamed to `to` in the draft. */
	onRename: (from: string, to: string) => void;
	/** The profile named `name` was deleted from the draft. */
	onDelete: (name: string) => void;
}) => {
	const [open, setOpen] = useState<OpenEntry>(null);
	const addButton = useRef<HTMLButtonElement>(null);
	// The open profile's "Add variable" button.
	const addVarButton = useRef<HTMLButtonElement>(null);
	const profiles = draft.envProfiles ?? [];
	const problem = validateProfiles(profiles);

	const patch = (i: number, next: EnvProfile) =>
		setDraft({ ...draft, envProfiles: profiles.map((p, j) => (j === i ? next : p)) });

	return (
		<SettingsCard heading="Environment profiles">
			<SettingsRow
				label="Active profile"
				htmlFor="set-env-active-profile"
				help="Applies to harnesses started after the change; restart a running one to pick it up."
				control={
					<select
						id="set-env-active-profile"
						className="sk-select"
						value={draft.activeEnvProfile ?? ""}
						onChange={(e) => setDraft(withActiveProfile(draft, e.target.value || null))}
					>
						<option value="">None</option>
						{profileNames(draft).map((n, i) => (
							<option key={i} value={n}>
								{n}
							</option>
						))}
					</select>
				}
			/>
			{profiles.map((p, i) => (
				// Index keys: the name is user-editable, so not a stable identity.
				<EnvListRow
					key={i}
					name={p.name}
					noun="profile"
					summary={profileSummary(p, draft.activeEnvProfile === p.name)}
					fieldsId={`set-env-profile-${i}`}
					open={open?.index === i}
					onToggle={() => setOpen(toggleOpen(open, i))}
				>
					<label className="set-env-item-field">
						<span>Name</span>
						<input
							ref={open?.added ? focusOnMount : undefined}
							className="sk-input"
							value={p.name}
							placeholder="Profile name"
							spellCheck={false}
							onChange={(e) => {
								onRename(p.name, e.target.value);
								setDraft(renameProfile(draft, i, e.target.value));
							}}
						/>
					</label>
					{p.vars.map((v, j) => (
						<VarRow
							key={j}
							v={v}
							onChange={(next) =>
								patch(i, { ...p, vars: p.vars.map((x, k) => (k === j ? next : x)) })
							}
							onRemove={() => {
								patch(i, { ...p, vars: p.vars.filter((_, k) => k !== j) });
								addVarButton.current?.focus();
							}}
						/>
					))}
					<EnvNameHelp />
					<div className="set-env-item-actions">
						<button
							ref={open?.index === i ? addVarButton : undefined}
							type="button"
							className="sk-btn"
							onClick={() =>
								patch(i, { ...p, vars: [...p.vars, { key: "", value: "", unset: false }] })
							}
						>
							Add variable
						</button>
						<button
							type="button"
							className="sk-btn"
							onClick={() => {
								onDelete(p.name);
								setDraft(deleteProfile(draft, i));
								setOpen(openAfterRemove(open, i));
								addButton.current?.focus();
							}}
						>
							Delete profile
						</button>
					</div>
				</EnvListRow>
			))}
			{problem && (
				<div className="set-env-block">
					<div className="sk-env-banner sk-env-err">{problem}</div>
				</div>
			)}
			<EnvAddRow
				buttonRef={addButton}
				label="Add profile"
				onAdd={() => {
					setDraft(addProfile(draft));
					setOpen({ index: profiles.length, added: true });
				}}
			/>
		</SettingsCard>
	);
};
