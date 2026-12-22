import { createElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { AppShell, BootBody } from "./AppShell.tsx";
import { confirmDialog, getSnapshot, resolveConfirmDialog, subscribe } from "./confirmDialog.ts";

// No window on the server: the titlebar's controls ask for one off macOS.
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));
// Not under test, and its store has no server snapshot to render with.
vi.mock("./DaemonBanner.tsx", () => ({ DaemonBanner: () => null }));

const TITLE = "Restart daemon?";

// #1051: the daemon banner asks for confirmation in states that have no
// other overlays, so the shell itself has to mount the dialog host.
async function renderShellWithQuestion(children: ReactNode): Promise<string> {
	const unsubscribe = subscribe(() => {});
	const answer = confirmDialog({ title: TITLE, message: "m" });
	const html = renderToStaticMarkup(
		createElement(AppShell, { theme: "dark", density: "cozy", chromeFontPt: 13, children }),
	);
	resolveConfirmDialog(getSnapshot()?.id as number, false);
	await answer;
	unsubscribe();
	return html;
}

describe("AppShell", () => {
	it("shows a queued confirm dialog with no content", async () => {
		const html = await renderShellWithQuestion(null);
		expect(html.split(TITLE)).toHaveLength(2);
	});

	it("shows a queued confirm dialog before rooms have loaded", async () => {
		const body = createElement(BootBody, {
			titlebarProps: { activeRoomLabel: null, onOpenSettings: () => {} },
			loadFailed: null,
			onRetry: () => {},
		});
		const html = await renderShellWithQuestion(body);
		expect(html.split(TITLE)).toHaveLength(2);
	});
});
