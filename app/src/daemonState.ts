// The webview's view of the connection between Skein's Rust shell and the
// daemon (#800). Pure: types, the decision function, the banner's text model
// and a small store. The Tauri boundary is daemonStateMirror.ts.
//
// Why a page reloads when it meets a new connection: no frontend mirror can
// re-sync after the daemon is replaced (a new daemon restarts its event seq at
// zero, which the rooms and phase mirrors would drop, and the PTY channels of
// the old connection are dead). A reload re-reads every snapshot and
// re-attaches the terminals, so the reload is the re-sync.

/// The system a daemon runs on (#1209); absent = the daemon did not say.
export type HostOs = "windows" | "macos" | "linux" | "other";

export type DaemonState =
	| { state: "connecting" }
	| { state: "connected"; instanceId: string; build: string; generation: number; os?: HostOs }
	| { state: "reconnecting" }
	| { state: "mismatch"; kind: "protocol" | "build"; daemon: string; app: string }
	| { state: "stopped"; reason: string }
	| { state: "failed"; message: string }
	| { state: "refused"; reason: RefusedReason; message: string };

/// Why a remote host turned this device away (never the local daemon).
export type RefusedReason =
	| "revoked"
	| "expired"
	| "unauthorized"
	| "keyMismatch"
	| "deviceLimit"
	| "wrongDaemon"
	| "noToken"
	// The stored address or key is unusable. Terminal: only removing the host helps.
	| "badEndpoint"
	// This app could not set up its own TLS client. Retry after a restart or update.
	| "tlsSetup";

/// What `skein://daemon-state` and `daemon_state` carry beside the state (#985):
/// the daemon's persistent id (null until the local daemon's first hello) and
/// whether it is the local one.
export interface DaemonIdentity {
	daemonId: string | null;
	isLocal: boolean;
}

/// The wire payload. The store and the banner are about the LOCAL daemon only:
/// an event with `isLocal === false` must not reach them.
export type DaemonStatePayload = DaemonState & DaemonIdentity;

export const DAEMON_STATE_EVENT = "skein://daemon-state";

/// What to do about a state. `none`: nothing to show or do.
export type DaemonDecision =
	| { kind: "none" }
	| { kind: "resync" }
	| { kind: "banner"; state: Exclude<DaemonState, { state: "connected" }> };

/// `bootGeneration`: the generation the page saw when it first learned the
/// state, `null` when that first state was not `connected` (or none is known).
export function decideDaemon(s: DaemonState | null, bootGeneration: number | null): DaemonDecision {
	if (s === null) return { kind: "none" };
	if (s.state === "connected") {
		return s.generation === bootGeneration ? { kind: "none" } : { kind: "resync" };
	}
	return { kind: "banner", state: s };
}

export type BannerActionKind = "start" | "reload" | "restartApp" | "restartDaemon";

export interface BannerModel {
	tone: "info" | "warn" | "error";
	text: string;
	/// Buttons, in order.
	actions: { kind: BannerActionKind; label: string }[];
}

const DIRTY_TEXT =
	"The Skein daemon was restarted. Saving still works; reload to reconnect once your files are saved.";

/// The banner for a decision; `null` renders nothing. `dirty`: unsaved Files
/// buffers exist (a resync must then not reload by itself).
export function bannerModel(d: DaemonDecision, dirty: boolean): BannerModel | null {
	if (d.kind === "none") return null;
	if (d.kind === "resync") {
		// A clean page reloads at once, so this only shows while it is about to.
		return dirty
			? { tone: "warn", text: DIRTY_TEXT, actions: [{ kind: "reload", label: "Reload" }] }
			: { tone: "info", text: "Reconnecting to the Skein daemon…", actions: [] };
	}
	const s = d.state;
	switch (s.state) {
		case "connecting":
			return { tone: "info", text: "Connecting to the Skein daemon…", actions: [] };
		case "reconnecting":
			return {
				tone: "warn",
				text: "The Skein daemon stopped. Reconnecting… Terminals are frozen until it is back.",
				actions: [],
			};
		case "refused": // cannot occur for the local daemon; shown like a failure
		case "failed":
			return {
				tone: "error",
				text: `Could not reach the Skein daemon: ${s.message}`,
				actions: [{ kind: "start", label: "Retry" }],
			};
		case "stopped":
			// Starting the new daemon binary under the old app would be a
			// version mismatch, so after an update install only a restart helps.
			if (s.reason === "update") {
				return {
					tone: "warn",
					text: "The daemon is stopped for the update. Restart Skein to finish.",
					actions: [{ kind: "restartApp", label: "Restart Skein" }],
				};
			}
			return {
				tone: "warn",
				text: `The Skein daemon is stopped: ${s.reason}`,
				actions: [{ kind: "start", label: "Start daemon" }],
			};
		case "mismatch":
			return {
				tone: "error",
				text: `The Skein daemon does not match this app (${s.kind} mismatch: daemon ${s.daemon}, app ${s.app}).`,
				actions: [
					{ kind: "start", label: "Retry" },
					{ kind: "restartDaemon", label: "Restart daemon" },
				],
			};
	}
}

export interface DaemonStateSnapshot {
	state: DaemonState | null;
	bootGeneration: number | null;
}

/// The store. An `event` is always newer than a `snapshot` requested before
/// it was delivered, so a snapshot is dropped once any event has arrived.
export function createDaemonStateStore() {
	let snap: DaemonStateSnapshot = { state: null, bootGeneration: null };
	let sawEvent = false;
	const listeners = new Set<() => void>();
	const set = (s: DaemonState): void => {
		const first = snap.state === null;
		snap = {
			state: s,
			bootGeneration: first ? (s.state === "connected" ? s.generation : null) : snap.bootGeneration,
		};
		for (const cb of [...listeners]) cb();
	};
	return {
		getSnapshot: (): DaemonStateSnapshot => snap,
		subscribe(cb: () => void): () => void {
			listeners.add(cb);
			return () => {
				listeners.delete(cb);
			};
		},
		event(s: DaemonState & Partial<DaemonIdentity>): void {
			if (s.isLocal === false) return;
			sawEvent = true;
			set(s);
		},
		snapshot(s: DaemonState & Partial<DaemonIdentity>): void {
			if (sawEvent || s.isLocal === false) return;
			set(s);
		},
	};
}

export type DaemonStateStore = ReturnType<typeof createDaemonStateStore>;
