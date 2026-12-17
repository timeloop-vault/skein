import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App.tsx";
import { ControlCenterPopout } from "./controlCenter/ControlCenterPopout.tsx";
import { POPOUT_LABEL } from "./controlCenter/popoutProtocol.ts";
import { startDaemonStateMirror } from "./daemonStateMirror.ts";
import { resetPageStreams } from "./pageBoot.ts";
import { migratePrefKeysAtBoot } from "./prefsKeyMigration.ts";
import { resolveLocalDaemonId } from "./resolveLocalDaemonId.ts";
import "./tokens.css";
import "./base.css";

const rootEl = document.getElementById("root");
if (!rootEl) {
	throw new Error("Skein: #root element is missing from index.html");
}

// The pop-out window must not mount App: it loads rooms and asks the daemon to run harnesses.
const isPopout = getCurrentWindow().label === POPOUT_LABEL;

// Both windows follow the daemon connection and reload on a new one (#800).
startDaemonStateMirror();

const root = createRoot(rootEl);
const render = () =>
	root.render(<StrictMode>{isPopout ? <ControlCenterPopout /> : <App />}</StrictMode>);

if (isPopout) {
	render();
} else {
	// Main window only: close the previous page's streams before App opens any.
	// Then rewrite prefs that still hold bare room ids to keys (#986), before
	// any component reads them; it never throws and waits for the next boot
	// when the local daemon's id is not known yet. That wait is a reload, not
	// a lost session: a page whose first daemon state was not `connected` has
	// no bootGeneration, so the first `connected` is a "resync" (daemonState.ts
	// decideDaemon) and daemonStateMirror.ts reloads, which runs this again
	// with the id known, before the rooms load.
	void resetPageStreams()
		.then(() => migratePrefKeysAtBoot({ storage: localStorage, resolveId: resolveLocalDaemonId }))
		.then(render);
}
