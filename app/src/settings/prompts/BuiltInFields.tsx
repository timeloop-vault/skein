// The open fields of a built-in prompt.

import type { NudgeDef } from "../../nudgeRegistry.ts";
import { resetNudgeBody, setNudgeBody } from "../../nudgeStore.ts";
import { useDraft } from "./useDraft.ts";

export const BuiltInFields = ({
	def,
	title,
	body,
	edited,
}: {
	def: NudgeDef;
	title: string;
	body: string;
	edited: boolean;
}) => {
	const draft = useDraft(body, (text) => setNudgeBody(def.id, text));
	return (
		<>
			<textarea
				className="sk-textarea"
				spellCheck={false}
				rows={4}
				aria-label={title}
				value={draft.value}
				onChange={(e) => draft.onChange(e.target.value)}
				onBlur={draft.commit}
			/>
			<div className="pl-actions">
				<button
					type="button"
					className="sk-btn ghost"
					disabled={!edited}
					onClick={() => resetNudgeBody(def.id)}
				>
					Reset to default
				</button>
			</div>
		</>
	);
};
