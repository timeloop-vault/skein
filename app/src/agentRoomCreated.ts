// The one-way `skein://agent-room-created` event (#734): the daemon now
// creates the room for the `create_room` verb itself and only tells the
// webview, so it can show the "opened by <room>" toast.

import { asDaemonId, type DaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { HARNESS_ORDER } from "./data.tsx";
import type { NewToast } from "./toastStack.ts";
import type { HarnessKind } from "./types.ts";

export const AGENT_ROOM_CREATED_EVENT = "skein://agent-room-created";

export interface AgentRoomCreated {
	/** The daemon that created the room, from the event's top-level `daemon`;
	 *  null when it names none, and the toast then has nowhere to jump. */
	daemon: DaemonId | null;
	roomId: string;
	roomName: string;
	harnessId: string;
	harnessName: string;
	kind: HarnessKind;
	requesterRoomName: string;
}

/** The payload, or null unless every field is a string, `harnessId` is
 *  non-empty and `kind` is a known harness kind. */
export function parseAgentRoomCreated(raw: unknown): AgentRoomCreated | null {
	if (typeof raw !== "object" || raw === null) return null;
	const { daemon, roomId, roomName, harnessId, harnessName, kind, requesterRoomName } =
		raw as Record<string, unknown>;
	if (
		typeof roomId !== "string" ||
		typeof roomName !== "string" ||
		typeof harnessId !== "string" ||
		harnessId === "" ||
		typeof harnessName !== "string" ||
		typeof kind !== "string" ||
		!HARNESS_ORDER.includes(kind as HarnessKind) ||
		typeof requesterRoomName !== "string"
	) {
		return null;
	}
	let daemonId: DaemonId | null = null;
	if (typeof daemon === "string") {
		try {
			daemonId = asDaemonId(daemon);
		} catch {
			// malformed: no jump target
		}
	}
	if (daemonId === null) console.warn("[skein] agent-room-created without a usable daemon id");
	return {
		daemon: daemonId,
		roomId,
		roomName,
		harnessId,
		harnessName,
		kind: kind as HarnessKind,
		requesterRoomName,
	};
}

/** The "created" toast, built from the payload alone. */
export function agentRoomCreatedToast(p: AgentRoomCreated, id: string): NewToast {
	return {
		id,
		room: p.daemon === null || p.roomId === "" ? null : roomKey(p.daemon, p.roomId),
		harness: p.daemon === null || p.harnessId === "" ? null : harnessKey(p.daemon, p.harnessId),
		kind: p.kind,
		roomName: p.roomName,
		harnessName: p.harnessName,
		state: "created",
		requesterRoomName: p.requesterRoomName,
	};
}
