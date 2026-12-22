// Settings → Prompt library (#355, #1062): every prompt in one card, the
// built-ins first, then the user's own (#883), which show up in a harness's
// Actions menu after the built-ins. The daemon-sent context-limit nudge
// (`ContextNudgeRow`) is a daemon setting and sits in the host-scoped group.

import { useRef, useState } from "react";
import { addCustomNudge, removeCustomNudge, useCustomNudges } from "../../customNudgeStore.ts";
import { NUDGES } from "../../nudgeRegistry.ts";
import { useNudgeOverrides } from "../../nudgeStore.ts";
import { SettingsCard } from "../SettingsRows.tsx";
import { BuiltInFields } from "./BuiltInFields.tsx";
import { CustomFields } from "./CustomFields.tsx";
import { PromptRow } from "./PromptRow.tsx";
import { NO_OPEN_ROW, openAdded, promptRows, toggleRow } from "./promptList.ts";
import "./PromptList.css";

const CUSTOM_DESCRIPTION =
	"Listed after the built-ins in the Actions menu, unless the name or body is empty.";

export const PromptList = () => {
	const overrides = useNudgeOverrides();
	const custom = useCustomNudges();
	const [open, setOpen] = useState(NO_OPEN_ROW);
	const addRef = useRef<HTMLButtonElement | null>(null);

	const remove = (id: string) => {
		removeCustomNudge(id);
		setOpen(NO_OPEN_ROW);
		addRef.current?.focus();
	};

	return (
		<>
			<p className="pl-note">
				Pasted as one message, only when the harness is waiting at the end of its turn.
			</p>
			<SettingsCard>
				{promptRows(NUDGES, overrides, custom).map((row) => (
					<PromptRow
						key={row.key}
						title={row.title}
						edited={row.kind === "builtin" && row.edited}
						preview={row.preview}
						description={row.kind === "builtin" ? row.def.description : CUSTOM_DESCRIPTION}
						open={open.key === row.key}
						onToggle={() => setOpen((o) => toggleRow(o, row.key))}
					>
						{row.kind === "builtin" ? (
							<BuiltInFields def={row.def} title={row.title} body={row.body} edited={row.edited} />
						) : (
							<CustomFields
								nudge={row.nudge}
								first={row.first}
								last={row.last}
								selectName={open.selectName}
								onDelete={() => remove(row.nudge.id)}
							/>
						)}
					</PromptRow>
				))}
			</SettingsCard>
			<button
				ref={addRef}
				type="button"
				className="sk-btn"
				onClick={() => setOpen(openAdded(addCustomNudge("New prompt")))}
			>
				Add prompt
			</button>
		</>
	);
};
