// The list card of Settings → Trusted folders (#1134) for one daemon.

import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";
import {
	emptyText,
	hiddenText,
	hostInSentence,
	originText,
	sortFolders,
	type TrustedFolder,
	trustedAtText,
} from "./trustedFoldersModel.ts";
import { useTrustedFolders } from "./useTrustedFolders.ts";
import "./TrustedFoldersList.css";

/** The "stop trusting?" question in place of a row's Remove button. */
const Confirm = ({
	folder,
	held,
	onRemove,
	onKeep,
}: {
	folder: string;
	held: boolean;
	onRemove: () => void;
	onKeep: () => void;
}) => {
	const questionId = useId();
	const box = useRef<HTMLDivElement>(null);
	const keep = useRef<HTMLButtonElement>(null);
	useLayoutEffect(() => keep.current?.focus(), []);
	// Capture phase, so Escape closes the question and not the dialog, wherever
	// focus is. A hidden page's question leaves Escape alone.
	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key !== "Escape" || !box.current?.offsetParent) return;
			e.preventDefault();
			e.stopPropagation();
			onKeep();
		};
		document.addEventListener("keydown", onKey, true);
		return () => document.removeEventListener("keydown", onKey, true);
	}, [onKeep]);
	return (
		<div ref={box} className="sk-hosts-actions" role="group" aria-labelledby={questionId}>
			<span id={questionId} className="sk-help">
				Stop trusting this folder?
			</span>
			<button
				type="button"
				className="sk-btn primary"
				disabled={held}
				onClick={onRemove}
				aria-label={`Remove trust for ${folder}`}
			>
				Remove
			</button>
			<button
				ref={keep}
				type="button"
				className="sk-btn ghost"
				onClick={onKeep}
				aria-label={`Keep ${folder}`}
			>
				Keep
			</button>
		</div>
	);
};

/** False once the user has put focus somewhere else. */
const focusIsFree = () =>
	document.activeElement === null || document.activeElement === document.body;

const TrustedRow = ({
	folder: f,
	asking,
	held,
	error,
	onAsk,
	onKeep,
	onRemove,
	refocus,
	onRefocused,
}: {
	folder: TrustedFolder;
	asking: boolean;
	held: boolean;
	error: string | undefined;
	onAsk: () => void;
	onKeep: () => void;
	onRemove: () => void;
	/** The removal failed: take focus back once Remove is usable. */
	refocus: boolean;
	onRefocused: () => void;
}) => {
	const button = useRef<HTMLButtonElement>(null);
	// Set by "Keep": focus goes back to Remove once it is on the page again.
	const giveBack = useRef(false);
	useLayoutEffect(() => {
		if (asking || !giveBack.current) return;
		giveBack.current = false;
		button.current?.focus();
	}, [asking]);
	useLayoutEffect(() => {
		if (!refocus || held) return;
		if (focusIsFree()) button.current?.focus();
		onRefocused();
	}, [refocus, held, onRefocused]);
	return (
		<SettingsRow
			label={<span className="set-mono sk-trusted-path">{f.folder}</span>}
			help={
				<>
					Trusted {trustedAtText(f.trustedAtMs)} · {originText(f.origin)}
					{error !== undefined && (
						<span className="sk-trusted-error" role="alert">
							{error}
						</span>
					)}
				</>
			}
			control={
				asking ? (
					<Confirm
						folder={f.folder}
						held={held}
						onRemove={onRemove}
						onKeep={() => {
							giveBack.current = true;
							onKeep();
						}}
					/>
				) : (
					<button
						ref={button}
						type="button"
						className="sk-btn"
						disabled={held}
						onClick={onAsk}
						aria-label={`Remove ${f.folder}`}
					>
						Remove
					</button>
				)
			}
		/>
	);
};

export const TrustedFoldersList = ({ daemon, host }: { daemon: DaemonId | null; host: string }) => {
	const { state, refreshing, removing, notice, removeError, refresh, remove } =
		useTrustedFolders(daemon);
	const [confirmKey, setConfirmKey] = useState<string | null>(null);
	const list = state.status === "ready" ? state.list : null;
	const hidden = list ? hiddenText(list.hidden) : null;
	const where = hostInSentence(daemon === null, host);
	const heading = useRef<HTMLSpanElement>(null);
	const [refocusKey, setRefocusKey] = useState<string | null>(null);
	const refocused = useCallback(() => setRefocusKey(null), []);

	// A row that stays gets focus back; otherwise the heading does. Never when
	// the user has moved on.
	const removeFolder = async (f: TrustedFolder) => {
		setConfirmKey(null);
		if ((await remove(f)) === "kept") setRefocusKey(f.key);
		else if (focusIsFree()) heading.current?.focus();
	};

	return (
		<SettingsCard
			heading={
				<span ref={heading} tabIndex={-1}>
					On {where}
				</span>
			}
			headingControl={
				<button
					type="button"
					className="sk-btn"
					disabled={refreshing}
					onClick={() => {
						setConfirmKey(null);
						refresh();
					}}
				>
					{state.status === "error" ? "Retry" : "Refresh"}
				</button>
			}
		>
			{state.status === "loading" && <div className="sk-help sk-trusted-line">Loading…</div>}
			{state.status === "error" && (
				<div className="sk-hosts-error" role="alert">
					Could not load the trusted folders: {state.message}
				</div>
			)}
			{/* Always on the page, so a screen reader hears what lands in it. */}
			<div
				className={
					notice === null ? "sk-trusted-status" : "sk-trusted-status sk-help sk-trusted-line"
				}
				role="status"
			>
				{notice}
			</div>
			{list && list.folders.length === 0 && list.hidden === 0 && (
				<div className="sk-help sk-trusted-line">{emptyText(where)}</div>
			)}
			{list &&
				sortFolders(list.folders).map((f) => (
					<TrustedRow
						key={f.key}
						folder={f}
						asking={confirmKey === f.key}
						held={removing}
						error={removeError?.key === f.key ? removeError.message : undefined}
						onAsk={() => setConfirmKey(f.key)}
						onKeep={() => setConfirmKey(null)}
						onRemove={() => void removeFolder(f)}
						refocus={refocusKey === f.key}
						onRefocused={refocused}
					/>
				))}
			{hidden !== null && <div className="sk-help sk-trusted-line">{hidden}</div>}
		</SettingsCard>
	);
};
