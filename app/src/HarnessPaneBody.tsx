// One harness's pane inside the column: PTY terminal, design preview (or
// its docked placeholder, #551) or files browser, chosen by capability.

import { DesignDockedPlaceholder } from "./DesignDockedPlaceholder.tsx";
import {
	DesignHarnessBody,
	type DeviceChangeHandler,
	type EntryChangeHandler,
} from "./DesignHarnessBody.tsx";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { FilesBody } from "./FilesBody.tsx";
import { launchOf, runsItsTool, spawnArgv } from "./harnessLaunch.ts";
import { mountKeyFor } from "./harnessMounts.ts";
import { LiveTerminal } from "./LiveTerminal.tsx";
import type { ShellClaimSink } from "./opencodeShellClaim.ts";
import { StructuredView } from "./structured/StructuredView.tsx";
import type { Harness, Room } from "./types.ts";

interface HarnessBodyProps {
	harness: Harness;
	fontSize: number;
	// #158: copy-on-select setting — read live via a ref in LiveTerminal,
	// so toggling it applies to an already-running terminal without a
	// respawn. Threaded down exactly like fontSize.
	copyOnSelect: boolean;
	defaultShell: string[];
	visible: boolean;
	onShellRequest: (argv: string[]) => void;
	// Stamped on every `harness_actions` row this harness emits
	// (issue #80). Threaded down to LiveTerminal → attachClaudeEvents.
	roomId: string;
	/** The same room as a key (#986). */
	roomKey: RoomKey;
	// SSE-capture callback: L2c-2 captures opencode's auto-allocated
	// sessionID from the `session.created` event. App.tsx wires it
	// to setHarnessSessionId; `undefined` for non-opencode harnesses.
	onSessionCaptured: ((sessionId: string) => void) | undefined;
	// #116: L2c-2 decided the harness followed its TUI onto a different
	// root session (`/new` or a `/sessions` pick). App.tsx wires it to
	// replaceHarnessSessionId, same as Claude's clear/resume/fork
	// follow; `undefined` for non-opencode harnesses.
	onSessionFollowed: ((sessionId: string) => void) | undefined;
	// #517: persists/releases an opencode followed from the post-exit shell.
	opencodeClaim: ShellClaimSink | undefined;
}

const HarnessBody = ({
	harness,
	fontSize,
	copyOnSelect,
	defaultShell,
	visible,
	onShellRequest,
	roomId,
	roomKey,
	onSessionCaptured,
	onSessionFollowed,
	opencodeClaim,
}: HarnessBodyProps) => {
	if (harness.cmd && harness.cwd !== undefined) {
		// mountKey is a pure function of the record (#759): the daemon's
		// restartGen and the launch mode (tool, or the post-exit shell, #752),
		// never `cmd`. A change is a clean unmount + remount whose ensure
		// attaches to (or makes the daemon switch) the process.
		const argv = spawnArgv(harness) ?? harness.cmd;
		return (
			<LiveTerminal
				cmd={argv}
				expectCmd={harness.cmd}
				expectLaunch={launchOf(harness)}
				cwd={harness.cwd}
				mountKey={mountKeyFor(harness)}
				harnessId={harness.id}
				harnessKey={harness.key}
				roomId={roomId}
				roomKey={roomKey}
				harnessKind={harness.kind}
				sessionId={harness.sessionId}
				runsTool={runsItsTool(harness)}
				claimSessionId={
					harness.launch?.mode === "shell" ? harness.shellClaim?.sessionId : undefined
				}
				agent={harness.agent}
				envProfile={harness.envProfile}
				hermesProfile={harness.hermesProfile}
				onSessionCaptured={onSessionCaptured}
				onSessionFollowed={onSessionFollowed}
				opencodeClaim={opencodeClaim}
				fontSize={fontSize}
				copyOnSelect={copyOnSelect}
				defaultShell={defaultShell}
				visible={visible}
				onShellRequest={onShellRequest}
			/>
		);
	}
	return null;
};

interface HarnessPaneBodyProps extends Omit<HarnessBodyProps, "roomId" | "roomKey"> {
	room: Room;
	docked: boolean;
	onEntryChange: EntryChangeHandler;
	onDeviceChange: DeviceChangeHandler;
	onDesignDock: (harness: HarnessKey, docked: boolean) => void;
	onDesignShow: (harness: HarnessKey) => void;
}

export const HarnessPaneBody = ({
	room,
	docked,
	onEntryChange,
	onDeviceChange,
	onDesignDock,
	onDesignShow,
	...body
}: HarnessPaneBodyProps) => {
	const h = body.harness;
	if (h.frontEnd === "structured")
		return <StructuredView room={room} harness={h} visible={body.visible} />;
	if (HARNESS_KINDS[h.kind].capabilities.pty)
		return <HarnessBody {...body} roomId={room.id} roomKey={room.key} />;
	if (h.kind === "design") {
		// Docked: the right pane owns the one pane for this id.
		if (docked) {
			return (
				<DesignDockedPlaceholder
					onShow={() => onDesignShow(h.key)}
					onUndock={() => onDesignDock(h.key, false)}
				/>
			);
		}
		return (
			<DesignHarnessBody
				room={room}
				harness={h}
				visible={body.visible}
				onEntryChange={onEntryChange}
				onDeviceChange={onDeviceChange}
				dock={{ docked: false, onToggle: () => onDesignDock(h.key, true) }}
			/>
		);
	}
	return <FilesBody harnessKey={h.key} cwd={h.cwd ?? room.cwd ?? ""} visible={body.visible} />;
};
