// Replacing the daemon (#800, docs/skeind-p2b-design.md D6): the stop before
// an update install, and the "Restart daemon" button of a version mismatch.
// Pure: every effect is injected, so the decision tables are vitests.
// `exitGuard.ts` and `daemonStateMirror.ts` wire the real ones.

import {
	type DaemonStatus,
	harnessListText,
	pluralHarnesses,
	RESTART_TIMEOUT_MS,
	raceTimeout,
	STATUS_TIMEOUT_MS,
	STOP_TIMEOUT_MS,
	TIMED_OUT,
} from "./quitDaemon.ts";

export interface ConfirmOpts {
	title: string;
	message: string;
	confirmLabel: string;
	cancelLabel: string;
}

export interface ReplaceDeps {
	status: () => Promise<DaemonStatus>;
	stop: (reason: string) => Promise<unknown>;
	start: () => Promise<unknown>;
	restart: () => Promise<unknown>;
	/** Shows the confirm; true = the confirm button. */
	confirm: (opts: ConfirmOpts) => Promise<boolean>;
	/** Injectable timer: resolves after `ms`. */
	delay: (ms: number) => Promise<void>;
	log: (msg: string, err?: unknown) => void;
}

export function installConfirmTitle(count: number): string {
	return `Install the update and restart ${pluralHarnesses(count)}?`;
}

export const INSTALL_CONFIRM_BODY = "They stop for the install and resume when Skein starts again.";

/** Status, or null when the daemon cannot be asked. */
async function askStatus(deps: ReplaceDeps, what: string): Promise<DaemonStatus | null> {
	try {
		const result = await raceTimeout(deps.status(), deps.delay, STATUS_TIMEOUT_MS);
		if (result === TIMED_OUT) {
			deps.log(`daemon_status took too long; ${what}`);
			return null;
		}
		return result;
	} catch (err) {
		deps.log(`daemon_status failed; ${what}`, err);
		return null;
	}
}

/**
 * Runs after the unsaved-files guard, around the real `install()`. Resolves
 * false when the user cancelled (nothing touched). A failing or slow stop is
 * logged and the install goes on; a failing install restarts the daemon and
 * rethrows.
 */
export async function installWithDaemonStop(
	deps: ReplaceDeps,
	install: () => Promise<void>,
): Promise<boolean> {
	const status = await askStatus(deps, "stopping without a list");
	const running = status?.running ?? [];
	if (running.length > 0) {
		const ok = await deps.confirm({
			title: installConfirmTitle(running.length),
			message: `${INSTALL_CONFIRM_BODY}\n\n${harnessListText(running)}`,
			confirmLabel: "Install",
			cancelLabel: "Cancel",
		});
		if (!ok) return false;
	}
	try {
		const result = await raceTimeout(deps.stop("update"), deps.delay, STOP_TIMEOUT_MS);
		if (result === TIMED_OUT) deps.log("daemon_stop took too long; installing anyway");
	} catch (err) {
		deps.log("daemon_stop failed; installing anyway", err);
	}
	try {
		await install();
	} catch (err) {
		try {
			await deps.start();
		} catch (startErr) {
			deps.log("daemon_start after a failed install failed", startErr);
		}
		throw err;
	}
	return true;
}

export interface MismatchVersions {
	daemon: string;
	app: string;
}

export function restartConfirmTitle(count: number): string {
	return `Restart the Skein daemon and ${pluralHarnesses(count)}?`;
}

export function restartConfirmMessage(v: MismatchVersions, list: string): string {
	const head = `The running daemon is version ${v.daemon}; this app is ${v.app}. The harnesses stop and resume with the new daemon.`;
	return `${head}\n\n${list}`;
}

export const RESTART_UNKNOWN_BODY =
	"Any harnesses still running in the old daemon stop and resume with the new one.";

/**
 * The mismatch banner's "Restart daemon". Resolves false when cancelled.
 * The new state arrives through the state mirror.
 */
export async function restartMismatchedDaemon(
	deps: ReplaceDeps,
	v: MismatchVersions,
): Promise<boolean> {
	const status = await askStatus(deps, "confirming without a list");
	const running = status?.running ?? [];
	let opts: ConfirmOpts | null = null;
	if (running.length > 0) {
		opts = {
			title: restartConfirmTitle(running.length),
			message: restartConfirmMessage(v, harnessListText(running)),
			confirmLabel: "Restart",
			cancelLabel: "Cancel",
		};
	} else if (status === null) {
		opts = {
			title: "Restart the Skein daemon?",
			message: RESTART_UNKNOWN_BODY,
			confirmLabel: "Restart",
			cancelLabel: "Cancel",
		};
	}
	if (opts && !(await deps.confirm(opts))) return false;
	// The banner follows the real state through the mirror, so a restart that
	// never answers is only logged.
	const result = await raceTimeout(deps.restart(), deps.delay, RESTART_TIMEOUT_MS);
	if (result === TIMED_OUT) deps.log("daemon_restart took too long; no longer waiting");
	return true;
}
