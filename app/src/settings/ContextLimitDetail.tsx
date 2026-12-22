// The expanded row of the per-agent limits table (#1063).

import { type KeyboardEvent, type MouseEvent, useId } from "react";
import { fieldErrors, type LimitRow, type TouchedField } from "./contextLimitsDraft.ts";

/** For a button that acts on the row: the field keeps focus, so no blur adds an
 *  error line that moves the button away before the click lands. */
export const keepFocus = (e: MouseEvent) => e.preventDefault();

export const ContextLimitDetail = ({
	row,
	disabled,
	first,
	last,
	onEdit,
	onCommit,
	onMove,
	onRemove,
}: {
	row: LimitRow;
	disabled: boolean;
	first: boolean;
	last: boolean;
	onEdit: (patch: Partial<Pick<LimitRow, "pattern" | "limit" | "body">>) => void;
	onCommit: (field: TouchedField) => void;
	onMove: (delta: -1 | 1) => void;
	onRemove: () => void;
}) => {
	const id = useId();
	const errors = fieldErrors(row);

	const field = (name: "pattern" | "limit", label: string, placeholder: string) => {
		const inputId = `${id}-${name}`;
		const errorId = `${inputId}-error`;
		const error = errors[name];
		return (
			<div className="sk-cl-field">
				<label htmlFor={inputId}>{label}</label>
				<input
					id={inputId}
					className={`set-text-input sk-cl-${name}`}
					data-cl={name}
					value={row[name]}
					placeholder={placeholder}
					spellCheck={false}
					disabled={disabled}
					aria-invalid={error !== null}
					aria-describedby={error === null ? undefined : errorId}
					onChange={(e) => onEdit({ [name]: e.target.value })}
					onBlur={() => onCommit(name)}
					onKeyDown={(e: KeyboardEvent) => {
						if (e.key === "Enter" && !e.nativeEvent.isComposing) onCommit(name);
					}}
				/>
				{error !== null && (
					<div id={errorId} className="sk-default-agent-note err">
						{error}
					</div>
				)}
			</div>
		);
	};

	return (
		<div className="sk-cl-detail">
			<div className="sk-cl-fields">
				{field("pattern", "Agent pattern", "agent, e.g. plan*")}
				{field("limit", "Limit in tokens", "e.g. 150k")}
			</div>
			<div className="sk-cl-field">
				<label htmlFor={`${id}-body`}>Nudge text</label>
				<textarea
					id={`${id}-body`}
					className="set-text-input sk-cl-body"
					rows={3}
					value={row.body}
					placeholder="Empty = the default text"
					disabled={disabled}
					aria-describedby={`${id}-help`}
					onChange={(e) => onEdit({ body: e.target.value })}
					onBlur={() => onCommit("all")}
				/>
				<div id={`${id}-help`} className="sk-cl-help">
					Placeholders: <code>{"{tokens}"}</code> <code>{"{limit}"}</code> <code>{"{agent}"}</code>
				</div>
			</div>
			<div className="sk-cl-detail-actions">
				<button
					type="button"
					className="sk-btn"
					data-cl="up"
					disabled={disabled || first}
					onMouseDown={keepFocus}
					onClick={() => onMove(-1)}
				>
					Move up
				</button>
				<button
					type="button"
					className="sk-btn"
					data-cl="down"
					disabled={disabled || last}
					onMouseDown={keepFocus}
					onClick={() => onMove(1)}
				>
					Move down
				</button>
				<button
					type="button"
					className="sk-btn"
					disabled={disabled}
					onMouseDown={keepFocus}
					onClick={onRemove}
				>
					Remove
				</button>
			</div>
		</div>
	);
};
