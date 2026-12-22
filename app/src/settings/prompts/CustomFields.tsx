// The open fields of a custom prompt (#883).

import { useEffect, useRef } from "react";
import { flushSync } from "react-dom";
import { moveCustomNudge, updateCustomNudge } from "../../customNudgeStore.ts";
import type { CustomNudge } from "../../customNudges.ts";
import { useDraft } from "./useDraft.ts";

export const CustomFields = ({
	nudge,
	first,
	last,
	selectName,
	onDelete,
}: {
	nudge: CustomNudge;
	first: boolean;
	last: boolean;
	/** Focus the name with its text selected (a just-added prompt). */
	selectName: boolean;
	onDelete: () => void;
}) => {
	const id = nudge.id;
	// After a delete the unmount flush finds no such id and changes nothing.
	const name = useDraft(nudge.label, (label) => updateCustomNudge(id, { label }));
	const body = useDraft(nudge.body, (text) => updateCustomNudge(id, { body: text }));
	const nameRef = useRef<HTMLInputElement | null>(null);
	const upRef = useRef<HTMLButtonElement | null>(null);
	const downRef = useRef<HTMLButtonElement | null>(null);

	// At an end the pressed button disables and would drop the keyboard focus,
	// so hand it to the other one. flushSync: `disabled` must be current here.
	const move = (delta: -1 | 1) => {
		flushSync(() => moveCustomNudge(id, delta));
		const [pressed, other] = delta === -1 ? [upRef, downRef] : [downRef, upRef];
		if (pressed.current?.disabled) other.current?.focus();
	};

	useEffect(() => {
		if (!selectName) return;
		nameRef.current?.focus();
		nameRef.current?.select();
	}, [selectName]);

	return (
		<>
			<input
				ref={nameRef}
				className="sk-input"
				type="text"
				spellCheck={false}
				placeholder="Name"
				aria-label="Prompt name"
				value={name.value}
				onChange={(e) => name.onChange(e.target.value)}
				onBlur={name.commit}
			/>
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
					ref={upRef}
					type="button"
					className="sk-btn ghost"
					disabled={first}
					onClick={() => move(-1)}
				>
					Move up
				</button>
				<button
					ref={downRef}
					type="button"
					className="sk-btn ghost"
					disabled={last}
					onClick={() => move(1)}
				>
					Move down
				</button>
				<button type="button" className="sk-btn ghost" onClick={onDelete}>
					Delete
				</button>
			</div>
		</>
	);
};
