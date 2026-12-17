// terminalSetup — builds the xterm.js `Terminal` + `FitAddon` pair
// `useTerminalSpawn`'s mount effect wires up, plus the addons and URI
// click handling that go with it. Split out of LiveTerminal.tsx purely
// to keep that effect's file under the ~600-line house limit (#19); no
// behaviour change.

import { openUrl } from "@tauri-apps/plugin-opener";
import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import type { RoomKey } from "./daemonKeys.ts";
import type { HarnessCapabilities } from "./data.tsx";
import { linkOpener, openOwnLink } from "./ownLinkOpen.ts";
import { isMac } from "./shortcuts.ts";
import { fitTerminal } from "./terminalFit.ts";
import {
	isOwnSchemeLink,
	loadOwnLinkSchemes,
	ownLinkSchemes,
	shouldHostOpenLink,
	URI_REGEX,
} from "./terminalLinks.ts";
import { pathLinkProvider } from "./terminalPathLinks.ts";
import { attachWheelReports } from "./terminalWheel.ts";

/** Click-time link policy, mutated by the caller once `harness_ensure_running` resolves (#401). */
export interface LinkPolicy {
	mouseClicksDisabled: boolean;
}

/** Creates and opens a `Terminal` into `host`, wired with the fit addon,
 *  the Unicode 11 width table (#23), and Cmd/Ctrl-click URI opening
 *  (#24). Mirrors exactly what `LiveTerminal`'s mount effect used to do
 *  inline — see the comments below, moved verbatim.
 *
 *  `caps.opensClickedLinks` (#269) is true only for `claude`, whose
 *  fullscreen renderer opens a Cmd/Ctrl-clicked URL itself once mouse
 *  tracking is on.
 *
 *  `linkPolicy` is mutated by the caller once `harness_ensure_running` resolves
 *  (#401: `mouseClicksDisabled`) and read at click time.
 *
 *  With `caps.localPaths`, file paths in the output are Cmd/Ctrl-
 *  clickable too, relative ones resolved against `cwd` (#704, see
 *  terminalPathLinks.ts). */
export function createXterm(
	host: HTMLDivElement,
	fontSize: number,
	caps: Pick<HarnessCapabilities, "opensClickedLinks" | "localPaths">,
	linkPolicy: LinkPolicy,
	cwd: string,
	roomKey: RoomKey,
): { term: Terminal; fit: FitAddon } {
	const term = new Terminal({
		fontFamily: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace',
		fontSize,
		theme: {
			background: "#131418",
			foreground: "#e8e6df",
			cursor: "#c96442",
			selectionBackground: "#20232a",
		},
		cursorBlink: true,
		scrollback: 5000,
		allowProposedApi: true,
		// #158: Claude Code / opencode enable mouse reporting, so a
		// plain drag goes to the TUI instead of an xterm selection.
		// xterm's SelectionService already forces a selection on
		// Shift+drag on Windows/Linux (`shouldForceSelection`, no
		// option needed); on macOS the equivalent is Option+drag, gated
		// behind this option (default false).
		macOptionClickForcesSelection: true,
	});
	const fit = new FitAddon();
	term.loadAddon(fit);
	// Issue #23: Ink-based TUIs (Claude Code, opencode) compute
	// display widths using the `string-width` package, which uses
	// Unicode 11+ tables. xterm.js's default width calculation
	// uses Unicode 6 (circa 2010), so chars like → / ✓ / various
	// arrows are width-2 to Ink but width-1 to xterm. Every such
	// char drifts the cursor by one column, and Ink's incremental
	// streaming redraws stack on top of each other instead of
	// landing where the previous frame's content was — text and
	// dividers leak through. Submitting forces a full clear + redraw
	// so it self-heals on send, which is the smoking gun.
	// The Unicode 11 addon ships an updated wcwidth table that
	// matches what string-width sees. activeVersion = "11" engages
	// it (default stays "6" otherwise — addon must be both loaded
	// AND activated).
	term.loadAddon(new Unicode11Addon());
	term.unicode.activeVersion = "11";

	// Issue #24: Cmd-click (macOS) / Ctrl-click (Win/Linux) opens
	// URIs in the OS-registered handler. Two paths:
	//
	// 1. Plain-text URIs that appear in terminal output (e.g. claude
	//    printing a docs URL, gh printing a PR-create URL). Detected
	//    by WebLinksAddon with `URI_REGEX` (terminalLinks.ts), which
	//    widens the default http(s) to any `scheme://...`, so
	//    vscode://, slack://, file://, ssh://, etc. all work.
	//
	//    `mailto:` and other no-`://` URIs aren't supported via
	//    this provider — the addon's `isUrl` validator requires
	//    the matched text to start with `protocol://host`, and
	//    `mailto:` URLs have empty hosts. A custom link provider
	//    would be needed; deferred.
	//
	// 2. OSC 8 hyperlinks — the explicit terminal escape
	//    `\e]8;;url\e\\text\e]8;;\e\\` that `gh`, `ls --hyperlink`,
	//    etc. emit. Wired via `term.options.linkHandler`. xterm's
	//    default would call `window.open` which Tauri's WebKit
	//    refuses, so without this OSC 8 links are dead.
	//
	// Modifier check matches the rest of Skein: Cmd on mac, Ctrl
	// elsewhere (see shortcuts.ts). Without modifier, the click
	// falls through to xterm's normal selection behaviour.
	//
	// #269: with mouse tracking on, xterm forwards the same click to the
	// PTY (with the ctrl modifier), and a CLI like Claude Code's
	// fullscreen renderer opens the URL itself — so if we also open it
	// here, the user gets two tabs, and Skein's copy is cut short
	// because WebLinksAddon only matched the hard-wrapped visible text
	// while the CLI had the full URL. `shouldHostOpenLink` is read at
	// click time, not at setup, because mouse tracking flips on/off as
	// the TUI runs. We only defer on Win/Linux with clicks enabled:
	// macOS's Cmd is never forwarded (#571) and
	// CLAUDE_CODE_DISABLE_MOUSE_CLICKS makes the CLI ignore clicks
	// (#401, learned from the spawn result via `linkPolicy`).
	//
	// #813: this build's own `skein://` links are always Skein's to open
	// (modifier click, or a plain click while tracking is on); see
	// terminalLinks.ts. #821: Skein opens them in-app (resolved by Rust,
	// acted on by the deep-link code), with no OS round trip.
	void loadOwnLinkSchemes();
	const isModifierClick = (event: MouseEvent) => (isMac ? event.metaKey : event.ctrlKey);
	const handleUriClick = (event: MouseEvent, uri: string) => {
		const modifierHeld = isModifierClick(event);
		const hostOpens = shouldHostOpenLink({
			isMac,
			mouseClicksDisabled: linkPolicy.mouseClicksDisabled,
			mouseTrackingOn: term.modes.mouseTrackingMode !== "none",
			cliOpensClickedLinks: caps.opensClickedLinks,
			ownScheme: isOwnSchemeLink(uri, ownLinkSchemes()),
			modifierHeld,
		});
		// A plain click Skein doesn't open falls through to xterm untouched.
		if (!hostOpens && !modifierHeld) return;
		event.preventDefault();
		if (!hostOpens) {
			console.debug("[skein] deferring link open to CLI:", uri);
			return;
		}
		if (linkOpener(uri, ownLinkSchemes()) === "skein") {
			console.info("[skein] opening own link in-app:", uri);
			void openOwnLink(uri);
			return;
		}
		console.info("[skein] openUrl:", uri);
		void openUrl(uri).catch((err: unknown) => {
			const msg = err instanceof Error ? err.message : String(err);
			console.warn("[skein] openUrl failed:", uri, msg);
		});
	};
	term.loadAddon(new WebLinksAddon(handleUriClick, { urlRegex: URI_REGEX }));
	term.options.linkHandler = {
		activate: (event, uri) => handleUriClick(event, uri),
	};
	if (caps.localPaths) {
		term.registerLinkProvider(pathLinkProvider(term, cwd, isMac, roomKey));
	}

	// Trackpad scrolling in a mouse-tracking TUI: one wheel report per
	// line of travel, like a native macOS terminal (see terminalWheel.ts).
	// macOS only on purpose: Windows Terminal reports once per wheel
	// notch, and Claude Code scales its Windows profile for that, so
	// per-line reports there would overshoot.
	if (isMac) attachWheelReports(term);

	term.open(host);
	// If we're mounting into a hidden pane (e.g. an inactive room
	// at app boot), skip the initial fit. xterm's defaults (24×80) are
	// what we'll spawn the PTY with; the ResizeObserver tick that
	// fires when the pane becomes visible will refit and pty_resize.
	if (host.clientWidth > 0 && host.clientHeight > 0) {
		fitTerminal(term, fit);
	}
	return { term, fit };
}
