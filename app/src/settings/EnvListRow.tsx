// An entry of the Environment page's lists (#1049): a settings row that
// expands in place to its fields.

import type { ReactNode, Ref } from "react";
import "./EnvListRow.css";

/** Ref for a newly added entry's name field; selects it, so typing replaces a
 *  default name. Module-level, so React runs it only when the field takes it,
 *  not on every render. */
export const focusOnMount = (el: HTMLInputElement | null): void => {
	el?.focus();
	el?.select();
};

export function EnvListRow({
	name,
	monoName,
	noun,
	summary,
	monoSummary,
	fieldsId,
	open,
	onToggle,
	children,
}: {
	name: string;
	monoName?: boolean;
	/** What an unnamed entry is called in the button's accessible name. */
	noun: string;
	summary: string;
	monoSummary?: boolean;
	fieldsId: string;
	open: boolean;
	onToggle: () => void;
	/** The fields, rendered while open. */
	children: ReactNode;
}) {
	const named = name.trim() !== "";
	const spoken = named ? name.trim() : `unnamed ${noun}`;
	const nameClass = !named ? " set-env-item-unnamed" : monoName ? " set-mono" : "";
	return (
		<div className="set-env-item">
			<div className="set-row">
				<div className="set-row-text">
					<span className={`set-row-label${nameClass}`}>{named ? name : "(no name)"}</span>
					<span
						className={
							monoSummary
								? "set-row-help set-env-item-summary set-mono"
								: "set-row-help set-env-item-summary"
						}
					>
						{summary}
					</span>
				</div>
				<div className="set-row-control">
					<button
						type="button"
						className="sk-btn"
						aria-expanded={open}
						aria-controls={open ? fieldsId : undefined}
						aria-label={open ? `Done editing ${spoken}` : `Edit ${spoken}`}
						onClick={onToggle}
					>
						{open ? "Done" : "Edit"}
					</button>
				</div>
			</div>
			{open ? (
				<div className="set-env-item-fields" id={fieldsId}>
					{children}
				</div>
			) : null}
		</div>
	);
}

/** The help line under an expanded entry's name fields. */
export const EnvNameHelp = () => (
	<div className="sk-help">
		On macOS and Linux variable names are case-sensitive. Loopback is always kept in{" "}
		<code>NO_PROXY</code>.
	</div>
);

/** The "Add" button in its own row at the end of a list. */
export const EnvAddRow = ({
	label,
	onAdd,
	buttonRef,
}: {
	label: string;
	onAdd: () => void;
	/** Takes the focus when an entry is removed. */
	buttonRef: Ref<HTMLButtonElement>;
}) => (
	<div className="set-row set-env-item-add">
		<button ref={buttonRef} type="button" className="sk-btn" aria-label={label} onClick={onAdd}>
			Add
		</button>
	</div>
);
