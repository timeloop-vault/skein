// Settings → per-agent context limits (#843, table in #1063). Stored in
// settings.json (`SpawnSettings.contextLimits`); first matching pattern wins, no
// match uses the default limit above. There is no Save button: each edit saves.

import { Fragment, useId, useLayoutEffect, useRef } from "react";
import type { ContextLimitRule } from "./contextLimits.ts";
import { thresholdDisplay } from "./contextSize.ts";
import { ContextLimitDetail, keepFocus } from "./settings/ContextLimitDetail.tsx";
import {
	addRow,
	closeRow,
	commitRow,
	moveRow,
	openRow,
	removeRow,
} from "./settings/contextLimitsDraft.ts";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import { useContextLimitsDraft } from "./settings/useContextLimitsDraft.ts";
import type { SpawnSettings } from "./types.ts";
import "./Settings.css";
import "./ContextLimitsEditor.css";

export const ContextLimitsEditor = ({
	value,
	loaded,
	onSpawnSettings,
}: {
	value: ContextLimitRule[] | null | undefined;
	/** False while the first settings load is in flight. */
	loaded: boolean;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => {
	const { draft, act, edit, commit, error } = useContextLimitsDraft(value, onSpawnSettings);
	const { rows, openId } = draft;
	const detailId = useId();
	const root = useRef<HTMLDivElement>(null);
	// Selectors to try, in order, once the next render is in the DOM.
	const focusNext = useRef<string[] | null>(null);
	useLayoutEffect(() => {
		const wanted = focusNext.current;
		if (wanted === null) return;
		focusNext.current = null;
		for (const selector of wanted) {
			const el = root.current?.querySelector<HTMLElement>(`${selector}:not(:disabled)`);
			if (el) {
				el.focus();
				return;
			}
		}
	});

	const toggle = (id: number) => {
		// A row that never was valid goes away on close, so Add is the fallback.
		focusNext.current = [`[data-edit="${id}"]`, "[data-add]"];
		act((d) => (d.openId === id ? closeRow(commitRow(d, id)) : openRow(d, id)));
	};
	const add = () => {
		focusNext.current = ['[data-cl="pattern"]'];
		act(addRow);
	};
	const move = (id: number, delta: -1 | 1) => {
		const [same, other] = delta === -1 ? ["up", "down"] : ["down", "up"];
		focusNext.current = [`[data-cl="${same}"]`, `[data-cl="${other}"]`];
		act((d) => moveRow(commitRow(d, id), id, delta));
	};
	const remove = (id: number) => {
		focusNext.current = ["[data-add]"];
		act((d) => removeRow(d, id));
	};

	return (
		<div ref={root}>
			<SettingsRow
				label="Limit per agent"
				labelId="sk-cl-label"
				help={
					<>
						First matching pattern wins; <code>*</code> and <code>?</code> are wildcards, and case
						matters.
					</>
				}
				control={null}
			/>
			{rows.length > 0 && (
				<table className="sk-cl-table" aria-labelledby="sk-cl-label">
					<thead>
						<tr>
							<th scope="col">Agent</th>
							<th scope="col" className="sk-cl-num">
								Limit
							</th>
							<th scope="col">
								<span className="sk-cl-hidden">Edit</span>
							</th>
						</tr>
					</thead>
					<tbody>
						{rows.map((row, i) => {
							const open = row.id === openId;
							const name = row.saved?.pattern ?? "new limit";
							return (
								<Fragment key={row.id}>
									<tr>
										<td className="sk-cl-name">
											{row.saved === null ? (
												<span className="sk-cl-muted">New limit</span>
											) : (
												<>
													{row.saved.pattern}
													{row.saved.body && <span className="sk-cl-mark">custom text</span>}
												</>
											)}
										</td>
										<td className="sk-cl-num sk-cl-value">
											{row.saved !== null && thresholdDisplay(row.saved.limit)}
										</td>
										<td>
											<button
												type="button"
												className="sk-btn"
												data-edit={row.id}
												disabled={!loaded}
												aria-label={open ? `Done editing ${name}` : `Edit limit for ${name}`}
												aria-expanded={open}
												aria-controls={open ? detailId : undefined}
												onMouseDown={keepFocus}
												onClick={() => toggle(row.id)}
											>
												{open ? "Done" : "Edit"}
											</button>
										</td>
									</tr>
									{open && (
										<tr id={detailId}>
											<td colSpan={3}>
												<ContextLimitDetail
													row={row}
													disabled={!loaded}
													first={i === 0}
													last={i === rows.length - 1}
													onEdit={(patch) => edit(row.id, patch)}
													onCommit={(field) => commit(row.id, field)}
													onMove={(delta) => move(row.id, delta)}
													onRemove={() => remove(row.id)}
												/>
											</td>
										</tr>
									)}
								</Fragment>
							);
						})}
					</tbody>
				</table>
			)}
			{error && (
				<div className="sk-cl-error sk-default-agent-note err" role="alert">
					{error}
				</div>
			)}
			<div className="set-row sk-cl-add-row">
				<button
					type="button"
					className="sk-btn"
					data-add
					aria-label="Add limit"
					disabled={!loaded}
					onMouseDown={keepFocus}
					onClick={add}
				>
					Add
				</button>
			</div>
		</div>
	);
};
