// Settings → About: the updater's HTTP proxy (#614). One input, saved when
// committed (Enter or blur).

import { type FocusEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import {
	commitDecision,
	describeEffective,
	type ProxyFieldState,
	type SaveOutcome,
	settleSave,
	type UpdaterProxyDto,
	updaterProxyGet,
	updaterProxySet,
} from "./updaterProxy.ts";
import "./settings/SettingsControls.css";

const errText = (err: unknown): string => (err instanceof Error ? err.message : String(err));

// A rejected value outlives the dialog, which can close before the rejection
// arrives. Memory only, never logged: it may hold credentials.
let rejected: ProxyFieldState | undefined;

export const UpdaterProxyField = () => {
	const [dto, setDto] = useState<UpdaterProxyDto | undefined>(undefined);
	const [text, setText] = useState(rejected?.text ?? "");
	const [error, setError] = useState(rejected?.error);
	const [loadError, setLoadError] = useState<string | undefined>(undefined);
	const [loading, setLoading] = useState(true);
	const textRef = useRef(text);
	/** The trimmed value of the save in flight ("" = a clear). */
	const inFlight = useRef<string | undefined>(undefined);
	const stored = dto?.setting ?? "";

	const show = (next: ProxyFieldState) => {
		textRef.current = next.text;
		setText(next.text);
		setError(next.error);
	};

	useEffect(() => {
		void updaterProxyGet()
			.then((d) => {
				setDto(d);
				if (rejected) return;
				textRef.current = d.setting ?? "";
				setText(textRef.current);
			})
			.catch((err: unknown) => setLoadError(errText(err)))
			.finally(() => setLoading(false));
	}, []);

	const revert = () => {
		rejected = undefined;
		show({ text: stored, error: undefined });
	};

	const commit = () => {
		const submitted = textRef.current;
		if (inFlight.current === submitted.trim()) return;
		const decision = commitDecision(submitted, dto?.setting ?? null);
		if (decision.kind === "unchanged") {
			revert();
			return;
		}
		const value = decision.kind === "store" ? decision.value : null;
		inFlight.current = value ?? "";
		const settle = (outcome: SaveOutcome) => {
			if (inFlight.current === (value ?? "")) inFlight.current = undefined;
			const next = settleSave(textRef.current, submitted, stored, outcome);
			rejected = next.error === undefined ? undefined : next;
			show(next);
		};
		setError(undefined);
		void updaterProxySet(value).then(
			(d) => {
				setDto(d);
				settle({ ok: true, setting: d.setting });
			},
			(err: unknown) => settle({ ok: false, error: errText(err) }),
		);
	};

	const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
		if (e.nativeEvent.isComposing) return;
		if (e.key === "Enter") commit();
		if (e.key === "Escape" && (text !== stored || error)) {
			// Keeps the dialog's window listener from closing it.
			e.preventDefault();
			e.stopPropagation();
			revert();
		}
	};

	const onBlur = (e: FocusEvent<HTMLInputElement>) => {
		// The window lost focus, not the field: the value may be half typed.
		if (document.activeElement === e.currentTarget) return;
		commit();
	};

	return (
		<SettingsRow
			label="Update proxy"
			htmlFor="sk-updater-proxy"
			help={
				<>
					{error && (
						<div id="sk-updater-proxy-error" className="err" role="alert">
							{error}
						</div>
					)}
					{loadError && <div className="err">{loadError}</div>}
					{dto?.loadWarning && (
						<div className="err">
							updater.json could not be read and was ignored: {dto.loadWarning}
						</div>
					)}
					{dto?.settingHasCredentials && (
						<div>
							The saved user name and password are hidden. Include them again if you change the
							address.
						</div>
					)}
					<div>
						Leave empty to use the proxy environment variables or the system's manual proxy.
					</div>
					{dto && <div>{describeEffective(dto.effective)}</div>}
				</>
			}
			control={
				<div className="set-proxy-edit">
					<input
						id="sk-updater-proxy"
						className="sk-input set-mono"
						value={text}
						placeholder="host:port or http://host:port"
						spellCheck={false}
						disabled={loading}
						aria-invalid={error !== undefined}
						aria-describedby={error ? "sk-updater-proxy-error" : undefined}
						onChange={(e) => {
							rejected = undefined;
							show({ text: e.target.value, error: undefined });
						}}
						onKeyDown={onKeyDown}
						onBlur={onBlur}
					/>
				</div>
			}
		/>
	);
};
