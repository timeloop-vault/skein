import { useSyncExternalStore } from "react";
import { type BannerActionKind, bannerModel, decideDaemon } from "./daemonState.ts";
import {
	daemonRestartMismatched,
	daemonStart,
	daemonStateStore,
	hasUnsavedBuffers,
	reloadPage,
} from "./daemonStateMirror.ts";
import { restartApp } from "./exitGuard.ts";
import "./DaemonBanner.css";

/// One line at the bottom of the app while the daemon connection is anything
/// but connected and in step (#800). It takes no space otherwise and never
/// covers or disables the rest of the UI.
export function DaemonBanner() {
	const snap = useSyncExternalStore(daemonStateStore.subscribe, daemonStateStore.getSnapshot);
	const decision = decideDaemon(snap.state, snap.bootGeneration);
	const model = bannerModel(decision, hasUnsavedBuffers());
	if (!model) return null;
	const run = (kind: BannerActionKind): void => {
		const state = decision.kind === "banner" ? decision.state : null;
		switch (kind) {
			case "reload":
				reloadPage();
				return;
			case "start":
				daemonStart();
				return;
			case "restartApp":
				void restartApp().catch((e) => console.error("[skein] restart failed", e));
				return;
			case "restartDaemon":
				if (state?.state === "mismatch") daemonRestartMismatched(state);
				return;
		}
	};
	return (
		<div className={`sk-daemon-banner ${model.tone}`} role="status">
			<span className="sk-daemon-banner-text">{model.text}</span>
			{model.actions.map((a) => (
				<button key={a.kind} type="button" className="sk-btn" onClick={() => run(a.kind)}>
					{a.label}
				</button>
			))}
		</div>
	);
}
