// Status-bar segment: the plan limit windows the daemon last heard about (#900).

import { useEffect, useState } from "react";
import { describe } from "./planUsage.ts";
import { usePlanUsage } from "./planUsageMirror.ts";
import "./PlanUsageSeg.css";

const TICK_MS = 60_000;

export const PlanUsageSeg = () => {
	const usage = usePlanUsage();
	const [now, setNow] = useState(() => Date.now());
	useEffect(() => {
		const t = setInterval(() => setNow(Date.now()), TICK_MS);
		return () => clearInterval(t);
	}, []);
	const view = describe(usage, now);

	if (view.state === "unknown") {
		return (
			<span
				className="seg sk-planusage"
				title="No plan usage reported yet. It arrives after a Claude harness's first response."
			>
				<span className="sk-planusage-label">plan</span>
				<span className="sk-planusage-dim">—</span>
			</span>
		);
	}
	const asOf = view.age ? `As of ${view.age.replace(/^as of /, "")}` : "Up to date";
	if (view.state === "empty") {
		return (
			<span className="seg sk-planusage" title={`No plan limits reported. ${asOf}.`}>
				<span className="sk-planusage-label">plan</span>
				<span className="sk-planusage-dim">· no limits reported</span>
				{view.age && <span className="sk-planusage-dim">{view.age}</span>}
			</span>
		);
	}
	const title = [
		...view.items.map((i) => `${i.label} ${i.percent}${i.reset ? ` · ${i.reset}` : ""}`),
		asOf,
	].join("\n");
	return (
		<span className="seg sk-planusage" title={title}>
			<span className="sk-planusage-label">plan</span>
			{view.items.map((i) => (
				<span key={i.key} className={`sk-planusage-win sk-planusage-${i.level}`}>
					{i.label} {i.percent}
				</span>
			))}
			{view.age && <span className="sk-planusage-dim">{view.age}</span>}
		</span>
	);
};
