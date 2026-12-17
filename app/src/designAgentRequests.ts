// The `design.*` agent requests (#512, #548): panes / state / open_entry /
// set_device / show_element. Called from useAgentRequests; answers via
// `complete`. set_device validates strictly (`validateDevice`, never
// clamping) and persists through the toolbar's own path; it does not need a
// mounted pane. Never changes the active room or harness and never raises
// the window.

import type { RequestResult } from "./agentRequestsShared.ts";
import { type DaemonId, type HarnessKey, harnessKey, type RoomKey, roomKey } from "./daemonKeys.ts";
import {
	captureTargetResult,
	NO_PANE_RESULT,
	parseHarnessIdArgs,
	showDesignPane,
} from "./designCapture.ts";
import { parseShowChangesArgs } from "./designChanges.ts";
import {
	getDesignPane,
	paneSummaries,
	parseOpenEntryArgs,
	parsePanesArgs,
	parseSetDeviceArgs,
	parseShowElementArgs,
	parseStateArgs,
} from "./designControl.ts";
import { type DesignDevice, normalizeDevice, validateDevice } from "./designDevice.ts";
import { afterReveal, parseInvokeElementArgs } from "./designInvoke.ts";
import { type DesignReveal, revealPane } from "./designReveal.ts";
import type { Room } from "./types.ts";

export type DesignComplete = (id: string, ok?: unknown, error?: string) => Promise<void>;

export const DESIGN_KINDS = [
	"design.panes",
	"design.state",
	"design.open_entry",
	"design.set_device",
	"design.show_element",
	"design.invoke_element",
	"design.show_changes",
	"design.capture_target",
	"design.show_pane",
] as const;

export const isDesignKind = (kind: string): boolean =>
	(DESIGN_KINDS as readonly string[]).includes(kind);

/** `daemon` is the daemon that asked: the ids in `raw` are its bare ids. */
export async function handleDesignRequest(
	daemon: DaemonId,
	kind: string,
	id: string,
	raw: unknown,
	rooms: Room[],
	setEntry: (room: RoomKey, harness: HarnessKey, entry: string) => void,
	setDevice: (room: RoomKey, harness: HarnessKey, device: DesignDevice | undefined) => void,
	complete: DesignComplete,
	reveal: DesignReveal,
): Promise<void> {
	const fail = (error: string) => complete(id, undefined, error);
	const bad = <T>(r: RequestResult<T>): r is { ok: false; error: string } => !r.ok;
	const hk = (harnessId: string) => harnessKey(daemon, harnessId);
	const rk = (roomId: string) => roomKey(daemon, roomId);

	// #552: where the preview is painted. Reads only; never changes any UI.
	if (kind === "design.capture_target") {
		const p = parseHarnessIdArgs(raw);
		if (bad(p)) return fail(p.error);
		const pane = getDesignPane(hk(p.value.harnessId));
		if (!pane) return complete(id, NO_PANE_RESULT(globalThis.devicePixelRatio ?? 1));
		const entry = pane.getState().entry;
		return complete(
			id,
			captureTargetResult(reveal.activeRoomId(), pane.roomId, pane.captureTarget(), entry),
		);
	}

	// #552: make the pane visible, switching room when needed.
	if (kind === "design.show_pane") {
		const p = parseHarnessIdArgs(raw);
		if (bad(p)) return fail(p.error);
		const pane = getDesignPane(hk(p.value.harnessId));
		if (!pane) {
			return fail(`not_mounted: no design pane is mounted for harness "${p.value.harnessId}"`);
		}
		return complete(id, await showDesignPane(pane, reveal, hk(p.value.harnessId)));
	}

	if (kind === "design.panes") {
		const p = parsePanesArgs(raw);
		if (bad(p)) return fail(p.error);
		return complete(id, { panes: paneSummaries(rk(p.value.roomId)) });
	}

	if (kind === "design.state") {
		const p = parseStateArgs(raw);
		if (bad(p)) return fail(p.error);
		const pane = getDesignPane(hk(p.value.harnessId));
		if (!pane || pane.roomId !== rk(p.value.roomId)) {
			return fail(`not_mounted: no design pane is mounted for harness "${p.value.harnessId}"`);
		}
		return complete(id, pane.getState());
	}

	if (kind === "design.open_entry") {
		const p = parseOpenEntryArgs(raw);
		if (bad(p)) return fail(p.error);
		const { roomId, harnessId, entry } = p.value;
		const room = rooms.find((r) => r.key === rk(roomId));
		if (!room) return fail(`not_found: room "${roomId}" not found`);
		const harness = room.harnesses.find((h) => h.key === hk(harnessId));
		if (!harness) return fail(`not_found: harness "${harnessId}" not found in room "${roomId}"`);
		if (harness.kind !== "design") {
			return fail(`not_found: harness "${harnessId}" is not a design harness`);
		}
		const previous = harness.designEntry ?? null;
		setEntry(room.key, harness.key, entry);
		return complete(id, { entry, previous });
	}

	if (kind === "design.set_device") {
		const p = parseSetDeviceArgs(raw);
		if (bad(p)) return fail(p.error);
		const { roomId, harnessId, device } = p.value;
		const room = rooms.find((r) => r.key === rk(roomId));
		if (!room) return fail(`not_found: room "${roomId}" not found`);
		const harness = room.harnesses.find((h) => h.key === hk(harnessId));
		if (!harness) return fail(`not_found: harness "${harnessId}" not found in room "${roomId}"`);
		if (harness.kind !== "design") {
			return fail(`not_found: harness "${harnessId}" is not a design harness`);
		}
		const v = validateDevice(device);
		if (!v.ok) return fail(`bad_arguments: ${v.error}`);
		const previous = normalizeDevice(harness.designDevice) ?? null;
		setDevice(room.key, harness.key, v.value);
		return complete(id, { device: v.value ?? null, previous });
	}

	if (kind === "design.invoke_element") {
		const p = parseInvokeElementArgs(raw);
		if (bad(p)) return fail(p.error);
		const { roomId, harnessId, reveal: wantReveal, ...req } = p.value;
		const pane = getDesignPane(hk(harnessId));
		if (!pane || pane.roomId !== rk(roomId)) {
			return fail(`not_mounted: no design pane is mounted for harness "${harnessId}"`);
		}
		if (!pane.ready()) {
			return fail("not_ready: the design pane has not finished loading its preview yet");
		}
		const revealed = wantReveal
			? await revealPane(pane, reveal, rk(roomId), hk(harnessId))
			: undefined;
		let result: Awaited<ReturnType<typeof pane.invokeElement>>;
		try {
			result = await pane.invokeElement(req);
		} catch (err) {
			throw afterReveal(err, revealed);
		}
		return complete(id, revealed === undefined ? result : { ...result, revealed });
	}

	if (kind === "design.show_changes") {
		const p = parseShowChangesArgs(raw);
		if (bad(p)) return fail(p.error);
		const { roomId, harnessId, reveal: wantReveal, ...req } = p.value;
		const pane = getDesignPane(hk(harnessId));
		if (!pane || pane.roomId !== rk(roomId)) {
			return fail(`not_mounted: no design pane is mounted for harness "${harnessId}"`);
		}
		if (!pane.ready()) {
			return fail("not_ready: the design pane has not finished loading its preview yet");
		}
		const revealed = wantReveal
			? await revealPane(pane, reveal, rk(roomId), hk(harnessId))
			: undefined;
		const result = await pane.showChanges(req);
		return complete(id, revealed === undefined ? result : { ...result, revealed });
	}

	// design.show_element
	const p = parseShowElementArgs(raw);
	if (bad(p)) return fail(p.error);
	const { roomId, harnessId, reveal: wantReveal, ...req } = p.value;
	const pane = getDesignPane(hk(harnessId));
	if (!pane || pane.roomId !== rk(roomId)) {
		return fail(`not_mounted: no design pane is mounted for harness "${harnessId}"`);
	}
	if (!pane.ready()) {
		return fail("not_ready: the design pane has not finished loading its preview yet");
	}
	const revealed = wantReveal
		? await revealPane(pane, reveal, rk(roomId), hk(harnessId))
		: undefined;
	const result = await pane.showElement(req);
	return complete(id, revealed === undefined ? result : { ...result, revealed });
}
