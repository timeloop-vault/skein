// Settings → per-agent context limits (#843). Stored in settings.json
// (`SpawnSettings.contextLimits`); first matching pattern wins, no match uses
// the default limit above. Edits are a local draft, saved with the Save button.

import { useEffect, useState } from "react";
import { type ContextLimitRule, ruleError, toRule } from "./contextLimits.ts";
import { formatContextTokens, parseTokenCount } from "./contextSize.ts";
import { queueSettingsWrite } from "./envProfileStore.ts";
import { useSettingsDaemon, useSettingsInvoke } from "./hosts/settingsDaemon.ts";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import type { SpawnSettings, SpawnSettingsPayload } from "./types.ts";
import "./SpawnEnvPanel.css";
import "./ContextLimitsEditor.css";

interface Row {
	pattern: string;
	/** What the user typed: "150k", "150000". */
	limit: string;
	body: string;
	/** The custom-text box is open. */
	showBody: boolean;
}

const limitText = (n: number): string => {
	const compact = formatContextTokens(n);
	return parseTokenCount(compact) === n ? compact : String(n);
};

const toRows = (rules: readonly ContextLimitRule[]): Row[] =>
	rules.map((r) => ({
		pattern: r.pattern,
		limit: limitText(r.limit),
		body: r.body ?? "",
		showBody: (r.body ?? "").trim() !== "",
	}));

const rowError = (r: Row): string | null =>
	ruleError({ pattern: r.pattern, limit: parseTokenCount(r.limit) });

/** The rules the draft would save, or null while any row is invalid. */
const toRules = (rows: readonly Row[]): ContextLimitRule[] | null => {
	const out: ContextLimitRule[] = [];
	for (const r of rows) {
		const limit = parseTokenCount(r.limit);
		if (ruleError({ pattern: r.pattern, limit }) !== null || typeof limit !== "number") return null;
		out.push(toRule(r.pattern, limit, r.body));
	}
	return out;
};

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
	const call = useSettingsInvoke();
	const settingsDaemon = useSettingsDaemon();
	const [rows, setRows] = useState<Row[]>(() => toRows(value ?? []));
	const [error, setError] = useState<string | null>(null);
	const [busy, setBusy] = useState(false);

	// Adopt what the backend confirmed (a load or our own save).
	useEffect(() => {
		setRows(toRows(value ?? []));
	}, [value]);

	const saved = JSON.stringify(value ?? []);
	const pending = toRules(rows);
	const dirty = pending === null ? true : JSON.stringify(pending) !== saved;
	const blocked = pending === null;

	const patch = (i: number, p: Partial<Row>) =>
		setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...p } : r)));
	const move = (i: number, delta: number) =>
		setRows((rs) => {
			const j = i + delta;
			const row = rs[i];
			if (j < 0 || j >= rs.length || row === undefined) return rs;
			const next = [...rs];
			next.splice(i, 1);
			next.splice(j, 0, row);
			return next;
		});

	const save = async () => {
		if (pending === null) return;
		setBusy(true);
		setError(null);
		try {
			// Re-read inside the shared write chain, so a save from another
			// section that landed first is not overwritten by a stale copy.
			await queueSettingsWrite(async () => {
				const current = await call<SpawnSettingsPayload>("spawn_settings_load");
				await onSpawnSettings({ ...current.settings, contextLimits: pending });
			}, settingsDaemon?.daemon ?? null);
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		} finally {
			setBusy(false);
		}
	};

	return (
		<SettingsRow
			wide
			label="Limit per agent"
			labelId="sk-cl-label"
			help={
				<>
					First matching pattern wins. Agents with no match use the default threshold. A pattern is
					the agent's name; <code>*</code> matches any run of characters and <code>?</code> one
					character, case-sensitive.
				</>
			}
			control={
				<div className="sk-cl-control" role="group" aria-labelledby="sk-cl-label">
					<div className="sk-list">
						{rows.map((r, i) => {
							const err = rowError(r);
							return (
								// Index keys: rows are positional and every field is user-editable.
								<div className="sk-cl-item" key={i}>
									<div className="sk-list-row">
										<input
											className="set-text-input sk-cl-pattern"
											value={r.pattern}
											placeholder="agent, e.g. plan*"
											spellCheck={false}
											disabled={!loaded}
											aria-label="Agent pattern"
											onChange={(e) => patch(i, { pattern: e.target.value })}
										/>
										<input
											className="set-text-input sk-cl-limit"
											value={r.limit}
											placeholder="e.g. 150k"
											spellCheck={false}
											disabled={!loaded}
											aria-label="Limit in tokens"
											onChange={(e) => patch(i, { limit: e.target.value })}
										/>
										<button
											type="button"
											className="sk-btn sk-list-btn"
											title="Custom nudge text"
											aria-pressed={r.showBody}
											onClick={() => patch(i, { showBody: !r.showBody })}
										>
											¶
										</button>
										<button
											type="button"
											className="sk-btn sk-list-btn"
											title="Move up"
											disabled={i === 0}
											onClick={() => move(i, -1)}
										>
											↑
										</button>
										<button
											type="button"
											className="sk-btn sk-list-btn"
											title="Move down"
											disabled={i === rows.length - 1}
											onClick={() => move(i, 1)}
										>
											↓
										</button>
										<button
											type="button"
											className="sk-btn sk-list-btn"
											title="Remove"
											onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}
										>
											✕
										</button>
									</div>
									{r.showBody && (
										<>
											<textarea
												className="set-text-input sk-cl-body"
												rows={3}
												value={r.body}
												placeholder="Nudge text for this agent (empty = the default text)"
												aria-label="Nudge text"
												onChange={(e) => patch(i, { body: e.target.value })}
											/>
											<div className="sk-help">
												Placeholders: <code>{"{tokens}"}</code> <code>{"{limit}"}</code>{" "}
												<code>{"{agent}"}</code>
											</div>
										</>
									)}
									{err && <div className="sk-default-agent-note err">{err}</div>}
								</div>
							);
						})}
						<button
							type="button"
							className="sk-btn sk-list-add"
							disabled={!loaded}
							onClick={() =>
								setRows((rs) => [...rs, { pattern: "", limit: "", body: "", showBody: false }])
							}
						>
							+ Add limit
						</button>
					</div>
					<div className="sk-cl-actions">
						<button
							type="button"
							className="sk-btn primary"
							disabled={!loaded || busy || !dirty || blocked}
							onClick={() => void save()}
						>
							Save limits
						</button>
						<button
							type="button"
							className="sk-btn ghost"
							disabled={!dirty || busy}
							onClick={() => setRows(toRows(value ?? []))}
						>
							Revert
						</button>
					</div>
					{error && <div className="sk-default-agent-note err">{error}</div>}
				</div>
			}
		/>
	);
};
