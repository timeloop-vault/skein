// The folder-trust question of a structured session whose start was refused
// (#1120): what the folder would bring, and the user's answer. A yes lets its
// hooks, environment settings and MCP servers run, so nothing here is focused
// or bound to a key. Everything read from the folder is rendered as plain text.

import { useCallback, useEffect, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { acceptFolderTrust, readFolderTrust } from "./api.ts";
import type { StartFailedCode } from "./skeinTags.ts";
import { TrustBrings } from "./TrustBrings.tsx";
import { acceptErrorLine, errorCode, trustOffer } from "./trustCard.ts";
import type { FolderTrustReport } from "./types.ts";
import "./permission.css";
import "./trust.css";

interface Props {
	harness: HarnessKey;
	/** The daemon's refusal text. */
	message: string;
	code: StartFailedCode;
}

type Read =
	| { status: "loading" }
	| { status: "failed"; error: string }
	| { status: "read"; report: FolderTrustReport };

interface Failure {
	code: string | null;
	line: string;
}

const Card = ({ harness, message, code }: Props) => {
	const [read, setRead] = useState<Read>({ status: "loading" });
	const [declined, setDeclined] = useState(false);
	const [busy, setBusy] = useState(false);
	const [failure, setFailure] = useState<Failure | null>(null);
	// The `not_storable` sentence once seen; kept until the view attaches again.
	const [notStorable, setNotStorable] = useState<string | null>(null);
	const latest = useRef(0);
	const alive = useRef(true);

	// Only the newest read is applied; unmounting outdates them all.
	const reload = useCallback(async () => {
		const mine = ++latest.current;
		setRead({ status: "loading" });
		try {
			const report = await readFolderTrust(harness);
			if (mine === latest.current) setRead({ status: "read", report });
		} catch (err) {
			const error = err instanceof Error ? err.message : String(err);
			if (mine === latest.current) setRead({ status: "failed", error });
		}
	}, [harness]);

	useEffect(() => {
		alive.current = true;
		void reload();
		return () => {
			alive.current = false;
			latest.current++;
		};
	}, [reload]);

	// A success changes nothing here: the stream's `started` removes the card.
	const accept = async (token: string) => {
		if (busy) return;
		setBusy(true);
		setFailure(null);
		try {
			await acceptFolderTrust(harness, token);
		} catch (err) {
			if (!alive.current) return;
			const failed = { code: errorCode(err), line: acceptErrorLine(err) };
			setFailure(failed);
			if (failed.code === "not_storable") setNotStorable(failed.line);
			// The old list and its token are no longer what the folder brings.
			if (failed.code === "changed") void reload();
		}
		if (alive.current) setBusy(false);
	};

	const review = () => {
		setDeclined(false);
		setFailure(null);
		void reload();
	};

	const errorLine = failure?.line ?? notStorable;
	const errorRow = errorLine ? (
		<div className="sv-trust-error" role="alert">
			{errorLine}
		</div>
	) : null;

	const body = () => {
		if (declined) {
			return (
				<div className="sv-trust-row">
					<span>Not trusted. The session did not start.</span>
					<button type="button" className="sv-opt" onClick={review}>
						Review
					</button>
				</div>
			);
		}
		if (read.status !== "read") {
			return (
				<>
					<div className="sv-trust-text">{message}</div>
					{errorRow}
					{read.status === "loading" ? (
						<div className="sv-trust-muted">Reading what this folder would bring…</div>
					) : (
						<>
							<div className="sv-trust-error">{read.error}</div>
							<div className="sv-trust-row">
								<button type="button" className="sv-opt" onClick={() => void reload()}>
									Try again
								</button>
							</div>
						</>
					)}
				</>
			);
		}
		const { report } = read;
		const offer = trustOffer(report, failure?.code ?? null, notStorable !== null);
		return (
			<>
				{offer.view === "trusted" ? (
					<div className="sv-trust-heading">This folder is trusted now.</div>
				) : (
					<>
						<div className="sv-trust-heading">Trust this folder?</div>
						<div className="sv-trust-folder">{report.folder}</div>
						{offer.covers ? <div className="sv-trust-text">{offer.covers}</div> : null}
						{offer.unreadable ? <div className="sv-trust-warn">{offer.unreadable}</div> : null}
						<TrustBrings report={report} nothingFound={offer.nothingFound} />
						<div className="sv-trust-muted">
							Not shown: instruction files such as CLAUDE.md, what a listed command or plugin does
							when it runs, and anything outside this folder's Claude settings.
						</div>
					</>
				)}
				<div className="sv-trust-foot">
					{errorRow}
					<div className="sv-trust-row">
						{offer.accept ? (
							<button
								type="button"
								className="sv-opt allow-once"
								disabled={busy}
								onClick={() => void accept(report.token)}
							>
								{offer.accept}
							</button>
						) : null}
						{offer.decline ? (
							<button
								type="button"
								className="sv-opt"
								disabled={busy}
								onClick={() => setDeclined(true)}
							>
								Not now
							</button>
						) : null}
					</div>
				</div>
			</>
		);
	};

	return (
		// Not a fieldset: that is for form fields.
		<div className="sv-trust" role="group" aria-label="Folder trust" data-code={code}>
			{body()}
		</div>
	);
};

/** Keyed by harness, so no report or answer carries over to another one. */
export const TrustCard = (props: Props) => <Card key={props.harness} {...props} />;
