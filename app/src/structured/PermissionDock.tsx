// The oldest pending permission dialog, docked above the prompt box (#938).
// The buttons are the dialog's own options, in the given order, labelled with
// the agent's text and styled by kind only.

import { useCallback, useEffect, useRef, useState } from "react";
import { asDaemonId, type HarnessKey, harnessKey } from "../daemonKeys.ts";
import {
	answerStructuredPermission,
	listStructuredPermissions,
	onStructuredPermissionsChanged,
} from "./api.ts";
import { optionStyle } from "./promptLogic.ts";
import type { PendingDialog } from "./types.ts";
import "./permission.css";

const errText = (err: unknown) => (err instanceof Error ? err.message : String(err));

export const PermissionDock = ({ harness }: { harness: HarnessKey }) => {
	const [dialogs, setDialogs] = useState<PendingDialog[]>([]);
	const [busy, setBusy] = useState<string | null>(null);
	const [error, setError] = useState<string | null>(null);

	const latest = useRef(0);

	// Only the newest request's answer is applied: an older list that resolves
	// late must not overwrite a newer one.
	const reload = useCallback(async () => {
		const mine = ++latest.current;
		try {
			const list = await listStructuredPermissions(harness);
			if (mine !== latest.current) return;
			setDialogs([...list].sort((a, b) => a.openedAtMs - b.openedAtMs));
			setError(null);
		} catch (err) {
			if (mine === latest.current) setError(errText(err));
		}
	}, [harness]);

	useEffect(() => {
		let cancelled = false;
		let unlisten: (() => void) | undefined;
		void reload();
		onStructuredPermissionsChanged((p) => {
			// The event names the daemon and the bare ids; two daemons can share an id.
			if (harnessKey(asDaemonId(p.daemon), p.harnessId) === harness) void reload();
		})
			.then((un) => {
				if (cancelled) un();
				else unlisten = un;
			})
			.catch(() => {});
		return () => {
			cancelled = true;
			unlisten?.();
		};
	}, [harness, reload]);

	const dialog = dialogs[0];
	if (!dialog) return error ? <div className="sv-perm-err">{error}</div> : null;

	const answer = async (optionId: string) => {
		if (busy !== null) return;
		setBusy(optionId);
		setError(null);
		try {
			await answerStructuredPermission(harness, dialog.requestId, {
				outcome: "selected",
				optionId,
			});
		} catch (err) {
			setError(errText(err));
		} finally {
			setBusy(null);
			void reload();
		}
	};

	return (
		<div className="sv-perm" key={String(dialog.requestId)}>
			<div className="sv-perm-head">
				<span className="sv-perm-glyph">!</span>
				<span className="sv-perm-label">permission</span>
				{dialogs.length > 1 ? <span className="sv-perm-queue">1 of {dialogs.length}</span> : null}
				<span className="sv-perm-title">{dialog.title ?? dialog.toolName ?? "request"}</span>
				{dialog.title && dialog.toolName ? (
					<span className="sv-perm-tool">{dialog.toolName}</span>
				) : null}
				<span className="sv-perm-who">{dialog.agentType ?? "main session"}</span>
			</div>
			<div className="sv-perm-opts">
				{dialog.options.map((opt, i) => (
					<button
						key={opt.optionId}
						type="button"
						disabled={busy !== null}
						className={`sv-opt ${optionStyle(opt.kind)}${busy === opt.optionId ? " chosen" : ""}`}
						onClick={() => void answer(opt.optionId)}
					>
						<span className="sv-opt-key">{i + 1}</span>
						<span>{opt.name}</span>
					</button>
				))}
			</div>
			{error ? <div className="sv-perm-err">{error}</div> : null}
		</div>
	);
};
