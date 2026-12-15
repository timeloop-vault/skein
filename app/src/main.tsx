import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App.tsx";
import { ControlCenterPopout } from "./controlCenter/ControlCenterPopout.tsx";
import { POPOUT_LABEL } from "./controlCenter/popoutProtocol.ts";
import { startDaemonStateMirror } from "./daemonStateMirror.ts";
import { resetPageStreams } from "./pageBoot.ts";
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
	void resetPageStreams().then(render);
}
