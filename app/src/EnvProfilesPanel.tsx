// Settings > Environment: named env profiles (#615), the body of the
// "Environment profiles" card. Edits the page's draft; saving is the page's
// Save button.

import {
	addProfile,
	deleteProfile,
	profileNames,
	renameProfile,
	validateProfiles,
	withActiveProfile,
} from "./envProfiles.ts";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import type { EnvProfile, EnvProfileVar, SpawnSettings } from "./types.ts";
import "./EnvProfilesPanel.css";

interface Props {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
	/** Profile `from` was renamed to `to` in the draft. */
	onRename: (from: string, to: string) => void;
	/** The profile named `name` was deleted from the draft. */
	onDelete: (name: string) => void;
}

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

export const EnvProfilesPanel = ({ draft, setDraft, onRename, onDelete }: Props) => {
	const profiles = draft.envProfiles ?? [];
	const problem = validateProfiles(profiles);

	const patch = (i: number, next: EnvProfile) =>
		setDraft({ ...draft, envProfiles: profiles.map((p, j) => (j === i ? next : p)) });

	return (
		<>
			<SettingsRow
				label="Active profile"
				htmlFor="set-env-active-profile"
				help={
					<>
						Named sets of variables layered on top of the variables below. Applies to harnesses
						started after the change; restart a running one to pick it up. Loopback is always kept
						in <code>NO_PROXY</code>. On macOS and Linux variable names are case-sensitive:{" "}
						<code>HTTP_PROXY</code> and <code>http_proxy</code> are different variables.
					</>
				}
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
			<div className="set-env-block">
				{profiles.map((p, i) => (
					// Index keys: the name is user-editable, so not a stable identity.
					<div className="sk-envp-profile" key={i}>
						<div className="sk-list-row">
							<input
								className="sk-input"
								value={p.name}
								placeholder="Profile name"
								spellCheck={false}
								onChange={(e) => {
									onRename(p.name, e.target.value);
									setDraft(renameProfile(draft, i, e.target.value));
								}}
							/>
							<button
								type="button"
								className="sk-btn"
								onClick={() => {
									onDelete(p.name);
									setDraft(deleteProfile(draft, i));
								}}
							>
								Delete profile
							</button>
						</div>
						{p.vars.map((v, j) => (
							<VarRow
								key={j}
								v={v}
								onChange={(next) =>
									patch(i, { ...p, vars: p.vars.map((x, k) => (k === j ? next : x)) })
								}
								onRemove={() => patch(i, { ...p, vars: p.vars.filter((_, k) => k !== j) })}
							/>
						))}
						<button
							type="button"
							className="sk-btn sk-list-add"
							onClick={() =>
								patch(i, { ...p, vars: [...p.vars, { key: "", value: "", unset: false }] })
							}
						>
							Add variable
						</button>
					</div>
				))}
				{problem && <div className="sk-env-banner sk-env-err">{problem}</div>}
				<button
					type="button"
					className="sk-btn sk-list-add"
					onClick={() => setDraft(addProfile(draft))}
				>
					Add profile
				</button>
			</div>
		</>
	);
};
