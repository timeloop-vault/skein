// Settings → Nudges → Custom (#883): the editor for user-defined nudges.
// They show up in a harness's Actions menu after the built-ins.
//
// Editing follows `NudgesPanel.tsx`'s NudgeRow: a local draft per field,
// committed on blur rather than per keystroke, so a long body doesn't push
// a localStorage write and a store-wide re-render on every character.

import { useEffect, useRef, useState } from "react";
import {
	addCustomNudge,
	moveCustomNudge,
	removeCustomNudge,
	updateCustomNudge,
	useCustomNudges,
} from "./customNudgeStore.ts";
import type { CustomNudge } from "./customNudges.ts";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import "./PromptLibrary.css";
import "./CustomNudgesSection.css";

/// A draft over one committed field. Same ref pattern and reasoning as
/// NudgeRow: the refs are read only by the mount-once unmount flush (so it
/// does not re-arm on every keystroke) and are written synchronously
/// wherever the draft or committed value changes, never from a render body.
const useDraft = (committed: string, save: (value: string) => void) => {
	const [draft, setDraft] = useState(committed);
	const draftRef = useRef(draft);
	const committedRef = useRef(committed);
	const saveRef = useRef(save);
	saveRef.current = save;

	// Follow the store when the committed value changes from outside this
	// field's own typing. It never changes mid-keystroke (the draft is
	// local until blur), so this cannot clobber an edit in progress.
	useEffect(() => {
		setDraft(committed);
		draftRef.current = committed;
		committedRef.current = committed;
	}, [committed]);

	// Escape closes Settings without ever firing blur — flush on unmount
	// so a draft typed right before it is not silently lost.
	useEffect(() => {
		return () => {
			if (draftRef.current !== committedRef.current) saveRef.current(draftRef.current);
		};
	}, []);

	return {
		value: draft,
		onChange: (value: string) => {
			setDraft(value);
			draftRef.current = value;
		},
		commit: () => {
			if (draft !== committed) save(draft);
		},
	};
};

const CustomNudgeRow = ({
	nudge,
	first,
	last,
	autoFocus,
}: {
	nudge: CustomNudge;
	first: boolean;
	last: boolean;
	autoFocus: boolean;
}) => {
	const id = nudge.id;
	const name = useDraft(nudge.label, (label) => updateCustomNudge(id, { label }));
	const body = useDraft(nudge.body, (text) => updateCustomNudge(id, { body: text }));
	const nameRef = useRef<HTMLInputElement | null>(null);

	useEffect(() => {
		if (autoFocus) nameRef.current?.focus();
	}, [autoFocus]);

	return (
		<SettingsRow
			wide
			label={
				<input
					ref={nameRef}
					className="sk-input sk-custom-nudge-name"
					type="text"
					spellCheck={false}
					placeholder="Name"
					aria-label="Prompt name"
					value={name.value}
					onChange={(e) => name.onChange(e.target.value)}
					onBlur={name.commit}
				/>
			}
			control={
				<div className="pl-editor">
					<textarea
						className="sk-textarea"
						spellCheck={false}
						rows={4}
						placeholder="Text to paste into the harness"
						aria-label="Prompt body"
						value={body.value}
						onChange={(e) => body.onChange(e.target.value)}
						onBlur={body.commit}
					/>
					<div className="pl-actions">
						<button
							type="button"
							className="sk-btn ghost"
							disabled={first}
							onClick={() => moveCustomNudge(id, -1)}
						>
							Move up
						</button>
						<button
							type="button"
							className="sk-btn ghost"
							disabled={last}
							onClick={() => moveCustomNudge(id, 1)}
						>
							Move down
						</button>
						<button type="button" className="sk-btn ghost" onClick={() => removeCustomNudge(id)}>
							Delete
						</button>
					</div>
				</div>
			}
		/>
	);
};

export const CustomNudgesSection = () => {
	const nudges = useCustomNudges();
	const [focusId, setFocusId] = useState<string | undefined>(undefined);
	return (
		<>
			<SettingsCard heading="Custom">
				<p className="sk-custom-nudge-note">
					Custom prompts appear in a harness's Actions menu, after the built-ins. One with an empty
					name or body is not shown there.
				</p>
				{nudges.length === 0 && <p className="sk-custom-nudge-note">No custom prompts yet.</p>}
				{nudges.map((nudge, i) => (
					<CustomNudgeRow
						key={nudge.id}
						nudge={nudge}
						first={i === 0}
						last={i === nudges.length - 1}
						autoFocus={nudge.id === focusId}
					/>
				))}
			</SettingsCard>
			<div className="sk-custom-nudge-actions">
				<button type="button" className="sk-btn" onClick={() => setFocusId(addCustomNudge())}>
					Add prompt
				</button>
			</div>
		</>
	);
};
