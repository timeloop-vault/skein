// terminalPathLinks (#704) — Cmd/Ctrl-click a file path in terminal output to
// open it in the OS default app (Preview for a PNG, Finder for a folder).
// The URL matcher in terminalSetup.ts only takes `scheme://…`, so a bare
// `/private/tmp/…/shot.png` an agent prints was dead text.
//
// Only paths that exist are links: the provider asks the backend to stat
// every reading of every candidate around the hovered row in one IPC
// (xterm caches the reply while the pointer stays on that row), and a
// link takes its longest reading that exists — which is how a path a CLI
// broke across rows comes back whole (terminalPathText.ts). Relative
// paths resolve against the harness's spawn cwd, so a shell that has
// `cd`'d elsewhere resolves them from the wrong place — absolute paths
// are the case that matters.
//
// Unlike URL clicks on Windows/Linux, this never stands aside for the CLI
// (#269): that deferral exists because Claude Code opens the URLs it
// renders as links, and nothing shows it doing the same for a plain path.
//
// Binding (#873, pathClick.ts, pathClickStep), local daemon: Cmd/Ctrl-click
// opens externally; Cmd/Ctrl+Shift-click opens the file in the room's Files
// harness (openInRoomFiles), or, for an .html/.htm file (#875, inRoomTarget),
// in its Design harness (openInRoomDesign), and falls back to the external
// open when it declines (a directory, a path outside the room, no handler).
// Remote daemon (#991): candidates are resolved on the host (the `daemon`
// argument of resolve_terminal_paths), both click styles open only in the
// room's Files/Design harness, and a declined open shows a notice
// (REMOTE_PATH_NOTICE) instead of using the OS opener. Not
// Ctrl+Alt: AltGr is Ctrl+Alt on the Swedish layout. Mouse modifiers are not
// in shortcuts.ts BINDINGS, which is keyboard-only.
//
// Mouse tracking (#269): xterm forwards a mousedown to the PTY unless
// SelectionService.shouldForceSelection(ev) (CoreBrowserTerminal.ts:786).
// That is true for Shift on Windows/Linux (SelectionService.ts:442), so the
// CLI never sees a Ctrl+Shift click there. On macOS it is Alt-only
// (:438-439), so a Cmd+Shift click while tracking is on is still forwarded;
// Cmd is never forwarded as a modifier (#571) but the click itself is.

import { invoke } from "@tauri-apps/api/core";
import type { ILink, ILinkProvider, Terminal } from "@xterm/xterm";
import { reportRoomNotice } from "./argvFailure.ts";
import { daemonOfRoom, type RoomKey } from "./daemonKeys.ts";
import { openInRoomDesign } from "./designOpen.ts";
import { openInRoomFiles } from "./filesControl.ts";
import { isRemoteDaemon } from "./localDaemon.ts";
import {
	type InRoomResult,
	inRoomTarget,
	isLocalOnlyRefusal,
	pathClickAction,
	pathClickStep,
	REMOTE_PATH_NOTICE,
} from "./pathClick.ts";
import { pathLinks, rowsAround } from "./terminalPathText.ts";

export function pathLinkProvider(
	term: Terminal,
	cwd: string,
	isMac: boolean,
	roomKey: RoomKey,
): ILinkProvider {
	const daemon = daemonOfRoom(roomKey);
	const openExternal = (path: string) => {
		console.info("[skein] open path:", path);
		invoke("open_terminal_path", { daemon, path }).catch((err: unknown) => {
			// The local id was not known yet, so a remote room read as local (#991).
			if (isLocalOnlyRefusal(err)) {
				reportRoomNotice(REMOTE_PATH_NOTICE, roomKey);
				return;
			}
			console.warn("[skein] open path failed:", path, String(err));
		});
	};
	const open = (event: MouseEvent, path: string) => {
		const action = pathClickAction(event, isMac);
		if (!action) return;
		event.preventDefault();
		// Read at click time: the local id may only be learned after setup.
		const remote = isRemoteDaemon(daemon);
		const follow = (inRoom: InRoomResult) => {
			const step = pathClickStep(action, remote, inRoom);
			if (step === "external") openExternal(path);
			else if (step === "notice") reportRoomNotice(REMOTE_PATH_NOTICE, roomKey);
		};
		if (pathClickStep(action, remote, "pending") === "external") {
			follow("pending");
			return;
		}
		const target = inRoomTarget(path);
		const openIn = target === "design" ? openInRoomDesign : openInRoomFiles;
		openIn(roomKey, path)
			.then((opened) => follow(opened ? "opened" : "declined"))
			.catch((err: unknown) => {
				console.warn(`[skein] open in ${target} failed:`, path, String(err));
				follow("declined");
			});
	};
	return {
		provideLinks(y, callback) {
			const { rows, focus } = rowsAround(term.buffer.active, y);
			const found = pathLinks(rows, focus);
			const variants = found.flat();
			if (variants.length === 0) {
				callback(undefined);
				return;
			}
			invoke<(string | null)[]>("resolve_terminal_paths", {
				daemon,
				cwd,
				candidates: variants.map((v) => v.path),
			})
				.then((resolved) => {
					const links: ILink[] = [];
					let i = 0;
					for (const link of found) {
						const hit = link.map((v, k) => ({ v, path: resolved[i + k] })).find(({ path }) => path);
						i += link.length;
						if (!hit?.path) continue;
						const path = hit.path;
						links.push({
							range: { start: hit.v.start, end: hit.v.end },
							text: hit.v.text,
							activate: (event) => open(event, path),
						});
					}
					callback(links.length > 0 ? links : undefined);
				})
				.catch((err: unknown) => {
					console.warn("[skein] resolve_terminal_paths failed:", String(err));
					callback(undefined);
				});
		},
	};
}
