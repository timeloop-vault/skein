// The Environment page's "Environment variables" card (#1040): variables
// forced into every harness.

import { useRef, useState } from "react";
import type { EnvVar, SpawnSettings } from "../types.ts";
import { EnvAddRow, EnvListRow, EnvNameHelp, focusOnMount } from "./EnvListRow.tsx";
import { type OpenEntry, openAfterRemove, toggleOpen, variableSummary } from "./envLists.ts";
import { SettingsCard } from "./SettingsRows.tsx";

export const EnvVarsCard = ({
	draft,
	setDraft,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
}) => {
	const [open, setOpen] = useState<OpenEntry>(null);
	const addButton = useRef<HTMLButtonElement>(null);
	const items = draft.extraEnv;

	const patch = (i: number, next: EnvVar) =>
		setDraft({ ...draft, extraEnv: items.map((v, j) => (j === i ? next : v)) });

	return (
		<SettingsCard heading="Environment variables">
			<div className="set-env-block">
				<div className="sk-help">
					Forced into every harness, for things a GUI launch loses like <code>JAVA_HOME</code> or{" "}
					<code>NVM_DIR</code>.
				</div>
			</div>
			{items.map((item, i) => (
				// Index keys: the name is user-editable, so not a stable identity.
				<EnvListRow
					key={i}
					name={item.key}
					noun="variable"
					summary={variableSummary(item)}
					monoName
					monoSummary
					fieldsId={`set-env-var-${i}`}
					open={open?.index === i}
					onToggle={() => setOpen(toggleOpen(open, i))}
				>
					<label className="set-env-item-field">
						<span>Name</span>
						<input
							ref={open?.added ? focusOnMount : undefined}
							className="sk-input"
							value={item.key}
							placeholder="NAME"
							spellCheck={false}
							onChange={(e) => patch(i, { ...item, key: e.target.value })}
						/>
					</label>
					<label className="set-env-item-field">
						<span>Value</span>
						<input
							className="sk-input"
							value={item.value}
							placeholder="value"
							spellCheck={false}
							onChange={(e) => patch(i, { ...item, value: e.target.value })}
						/>
					</label>
					<EnvNameHelp />
					<button
						type="button"
						className="sk-btn sk-list-add"
						onClick={() => {
							setDraft({ ...draft, extraEnv: items.filter((_, j) => j !== i) });
							setOpen(openAfterRemove(open, i));
							addButton.current?.focus();
						}}
					>
						Remove
					</button>
				</EnvListRow>
			))}
			<EnvAddRow
				buttonRef={addButton}
				label="Add environment variable"
				onAdd={() => {
					setDraft({ ...draft, extraEnv: [...items, { key: "", value: "" }] });
					setOpen({ index: items.length, added: true });
				}}
			/>
		</SettingsCard>
	);
};
