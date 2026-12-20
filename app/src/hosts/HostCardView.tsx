// Rendered in place of a remote room's harness column while its host is not
// connected (#989, D6). Nothing mounts under it, so no terminal, feed, review
// or files content exists for the room. Same card look as MissingFolderCard.

import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useState } from "react";
import { hostsRetry } from "./api.ts";
import type { HostCard } from "./hostPresence.ts";
import "../boot.css";
import "./HostCardView.css";

interface HostCardViewProps {
	card: HostCard;
	hostName: string;
	daemonId: string;
	onOpenHosts: () => void;
}

export const HostCardView = ({ card, hostName, daemonId, onOpenHosts }: HostCardViewProps) => {
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);

	const retry = async () => {
		setBusy(true);
		setError(null);
		try {
			await hostsRetry(daemonId);
		} catch (err: unknown) {
			setError(err instanceof Error ? err.message : String(err));
		} finally {
			setBusy(false);
		}
	};

	return (
		<div className="sk-boot-error">
			<div className="sk-boot-error-card">
				<div className="sk-host-card-title">{card.title}</div>
				<div className="sk-boot-error-hint">Host: {hostName}</div>
				{card.body !== "" ? <div className="sk-boot-error-hint">{card.body}</div> : null}
				{card.detail ? <div className="sk-host-card-detail">{card.detail}</div> : null}
				{card.command ? (
					<div className="sk-host-card-command">
						<code>{card.command}</code>
						<button
							type="button"
							className="sk-btn"
							onClick={() => void writeText(card.command ?? "").catch(() => {})}
						>
							Copy
						</button>
					</div>
				) : null}
				{error !== null ? <div className="sk-boot-error-msg">{error}</div> : null}
				{card.action !== "none" ? (
					<div className="sk-boot-error-actions">
						{card.action === "retry" ? (
							<button
								type="button"
								className="sk-btn primary"
								disabled={busy}
								onClick={() => void retry()}
							>
								Retry now
							</button>
						) : (
							<button type="button" className="sk-btn primary" onClick={onOpenHosts}>
								Open Hosts settings
							</button>
						)}
					</div>
				) : null}
			</div>
		</div>
	);
};
