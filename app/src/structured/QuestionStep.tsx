// One question of the question dock (#1169). Every string from the agent is
// outside text and is rendered as plain text.

import { useId } from "react";
import type { StepDraft } from "./questionDraft.ts";
import type { QuestionItem } from "./types.ts";

interface Props {
	item: QuestionItem;
	draft: StepDraft;
	/** "Question i of n", or null for a lone question. */
	progress: string | null;
	onToggle: (label: string) => void;
	onText: (text: string) => void;
}

export const QuestionStep = ({ item, draft, progress, onToggle, onText }: Props) => {
	// Radio groups are document wide by name, and hidden panes stay mounted.
	const name = useId();
	const previews = item.options.filter((o) => o.preview && draft.selected.includes(o.label));
	return (
		<>
			{progress || item.header ? (
				<div className="sv-q-meta">
					{progress ? <span>{progress}</span> : null}
					{item.header ? <span className="sv-perm-queue">{item.header}</span> : null}
				</div>
			) : null}
			<fieldset className="sv-q-set">
				<legend className="sv-q-text">{item.question}</legend>
				{item.options.map((opt, i) => {
					const checked = draft.selected.includes(opt.label);
					return (
						<label key={i} className="sv-q-opt">
							<input
								type={item.multiSelect ? "checkbox" : "radio"}
								name={name}
								checked={checked}
								onChange={() => onToggle(opt.label)}
								// A checked radio fires no change, so the click clears it.
								onClick={() => {
									if (!item.multiSelect && checked) onToggle(opt.label);
								}}
								// Space clicks only an unchecked radio. A held key repeats:
								// keep that from checking the cleared one again.
								onKeyDown={(e) => {
									if (item.multiSelect || e.key !== " " || !(checked || e.repeat)) return;
									e.preventDefault();
									if (!e.repeat) onToggle(opt.label);
								}}
							/>
							<span>
								<span className="sv-q-label">{opt.label}</span>
								{opt.description ? <span className="sv-q-desc">{opt.description}</span> : null}
							</span>
						</label>
					);
				})}
			</fieldset>
			{previews.map((opt) => (
				<pre key={opt.label} className="sv-q-preview">
					{opt.preview}
				</pre>
			))}
			{/* Not in a form: Enter here never submits. */}
			<label className="sv-q-other">
				<span>Other</span>
				<input
					type="text"
					value={draft.text}
					placeholder="Type an answer or a note"
					onChange={(e) => onText(e.target.value)}
				/>
			</label>
		</>
	);
};
