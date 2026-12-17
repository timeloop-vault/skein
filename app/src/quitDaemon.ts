// The "stop the daemon when I quit" step of the quit sequence (#800,
// docs/skeind-p2b-design.md D3). Pure: every effect is injected, so the
// whole decision table is a vitest. `quitFlow.ts` wires the real ones.

export interface RunningHarness {
	harnessId: string;
	roomId: string;
	roomName: string;
	harnessName: string;
	kind: string;
}

export interface DaemonStatus {
	pid: number;
	daemonId?: string;
	hostName?: string;
	running: RunningHarness[];
}

/** How long a stop may take before quitting anyway. */
export const STOP_TIMEOUT_MS = 25_000;
/** How long `daemon_status` may take before it counts as unknown. */
export const STATUS_TIMEOUT_MS = 5_000;
/** How long `daemon_restart` may take before the action stops waiting. */
export const RESTART_TIMEOUT_MS = 60_000;
/** Returned by `raceTimeout` when the timer won. */
export const TIMED_OUT: unique symbol = Symbol("timeout");

/** Races `p` against the injected timer. Rejections of `p` pass through. */
export function raceTimeout<T>(
	p: Promise<T>,
	delay: (ms: number) => Promise<void>,
	ms: number,
): Promise<T | typeof TIMED_OUT> {
	return Promise.race([p, delay(ms).then((): typeof TIMED_OUT => TIMED_OUT)]);
}

/** Harness lines shown in the confirm before "and N more". */
export const MAX_LISTED = 8;

/** One confirm line: "<room name> · <harness name>", empty names falling
 *  back to the kind, then the id. */
export function harnessLine(h: RunningHarness): string {
	const room = h.roomName.trim() || h.roomId;
	const harness = h.harnessName.trim() || h.kind.trim() || h.harnessId;
	return `${room} · ${harness}`;
}

/** "1 harness", "3 harnesses". */
export function pluralHarnesses(count: number): string {
	return `${count} harness${count === 1 ? "" : "es"}`;
}

/** The newline-separated harness list every daemon confirm shows. */
export function harnessListText(running: readonly RunningHarness[]): string {
	const lines = running.slice(0, MAX_LISTED).map(harnessLine);
	if (running.length > MAX_LISTED) lines.push(`and ${running.length - MAX_LISTED} more`);
	return lines.join("\n");
}

export function stopConfirmTitle(count: number): string {
	return `Quit Skein and stop ${pluralHarnesses(count)}?`;
}

export const stopConfirmMessage = harnessListText;

export interface QuitDaemonDeps {
	/** The stored option, read at quit time. */
	enabled: () => boolean;
	status: () => Promise<DaemonStatus>;
	stop: (reason: string) => Promise<unknown>;
	/** Shows the confirm; true = "Quit and stop". */
	confirm: (opts: {
		title: string;
		message: string;
		confirmLabel: string;
		cancelLabel: string;
	}) => Promise<boolean>;
	/** Injectable timer: resolves after `ms`. */
	delay: (ms: number) => Promise<void>;
	log: (msg: string, err?: unknown) => void;
}

/**
 * Runs after the unsaved-files confirm. Resolves true to go on quitting,
 * false when the user cancelled. Never rejects: a failed stop is logged
 * and the quit goes on (fail open).
 */
export async function daemonQuitStep(deps: QuitDaemonDeps): Promise<boolean> {
	if (!deps.enabled()) return true;
	let status: DaemonStatus | null = null;
	try {
		const result = await raceTimeout(deps.status(), deps.delay, STATUS_TIMEOUT_MS);
		if (result === TIMED_OUT) {
			// Connected but not answering: unknown, so quit without stopping.
			deps.log("daemon_status took too long; quitting without stopping");
			return true;
		}
		status = result;
	} catch (err) {
		// Not connected: nothing to name, and stopping is still tried below.
		deps.log("daemon_status failed; stopping without a list", err);
	}
	const running = status?.running ?? [];
	if (running.length > 0) {
		let ok: boolean;
		try {
			ok = await deps.confirm({
				title: stopConfirmTitle(running.length),
				message: stopConfirmMessage(running),
				confirmLabel: "Quit and stop",
				cancelLabel: "Cancel",
			});
		} catch (err) {
			deps.log("stop confirm failed; quitting without stopping", err);
			return true;
		}
		if (!ok) return false;
	}
	// Only call stop when the daemon is connected (status resolved).
	if (status === null) return true;
	try {
		const result = await raceTimeout(deps.stop("quit"), deps.delay, STOP_TIMEOUT_MS);
		if (result === TIMED_OUT) deps.log("daemon_stop took too long; quitting anyway");
	} catch (err) {
		deps.log("daemon_stop failed; quitting anyway", err);
	}
	return true;
}
