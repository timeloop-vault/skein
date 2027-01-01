// What "Accept connections" says (#1210): refusals, the state line and the
// confirm questions. Pure.

import type { ConfirmDialogOptions } from "../confirmDialog.ts";
import type { DeviceEntry } from "../hosts/types.ts";
import { acceptEndpoint, deviceName } from "./acceptNotices.ts";
import { isAllAddresses } from "./addressModel.ts";
import type { AcceptStatus } from "./types.ts";

export const FULL_LOGIN_TEXT =
	"A paired device is a full login to this computer as you: it can read your files and run any command.";

export const START_COMMAND_TEXT =
	"The command that started skeind (--listen or --workspace-root) decides this. To change it here, restart skeind without that option.";

const REFUSALS: Record<string, string> = {
	local_only: "Only Skein on this computer can change this. Open Settings there.",
	address_required: "Choose an address first.",
	invalid_address: "This is not a usable address. Choose one from the list.",
	invalid_port: "The port must be a number from 1 to 65535.",
	set_by_start_command: START_COMMAND_TEXT,
	data_dir_not_private:
		"Other accounts on this computer can reach Skein's data folder, so Skein does not accept connections. Only you, SYSTEM and Administrators may have access. Fix this on the folder under Properties, Security, then turn this on again. No restart is needed, unless skeind was started with --listen.",
	superseded: "A newer change replaced this one. Check the values and try again if needed.",
	shutting_down: "Skein is stopping. Try again when it runs again.",
};

/** A sentence for a refusal code of `accept_set`, with what to do. */
export function acceptErrorText(code: string): string {
	const split = code.indexOf(": ");
	const head = split < 0 ? code : code.slice(0, split);
	const why = split < 0 ? "" : ` (${code.slice(split + 2)})`;
	if (head === "invalid_workspace_root") {
		return `This folder cannot be the workspace root${why}. Choose another folder.`;
	}
	if (head === "save_failed") {
		return `Skein could not save the setting${why}. Check that the disk is not full and that you can write to Skein's data folder, then try again.`;
	}
	return REFUSALS[code] ?? `The change did not work: ${code}. Try again.`;
}

export interface StateLine {
	tone: "off" | "ok" | "warn";
	text: string;
	detail?: string;
}

// The OS error numbers of a failed bind: Linux, macOS, Windows.
const PORT_IN_USE = /\(os error (98|48|10048)\)/;
const ADDRESS_MISSING = /\(os error (99|49|10049)\)/;

/** The daemon's retry error in words, when it is a known one. */
function listenErrorText(s: AcceptStatus, error: string): string {
	if (PORT_IN_USE.test(error)) {
		return `Port ${s.port} is already used by another program on this computer. Choose another port.`;
	}
	if (ADDRESS_MISSING.test(error) && s.address !== undefined) {
		return `This computer does not have the address ${s.address} now, for example because the VPN is off.`;
	}
	return error;
}

export function stateLine(s: AcceptStatus): StateLine {
	if (s.unsupported !== undefined) {
		return { tone: "warn", text: "Off", detail: acceptErrorText(s.unsupported) };
	}
	if (s.state === "listening") {
		const n = s.connectedDevices;
		return {
			tone: "ok",
			text: `Listening on ${s.listening ?? acceptEndpoint(s)}`,
			detail: `${n} ${n === 1 ? "device" : "devices"} connected`,
		};
	}
	if (s.state === "retrying") {
		return {
			tone: "warn",
			text: "Waiting to listen. Skein tries again every 5 seconds.",
			...(s.error === undefined ? {} : { detail: listenErrorText(s, s.error) }),
		};
	}
	return {
		tone: "off",
		text: "Off",
		...(s.error === undefined ? {} : { detail: listenErrorText(s, s.error) }),
	};
}

const ALL_NETWORKS_TEXT =
	"This is all addresses: every network this computer joins can reach the port.";

export function turnOnConfirm(a: {
	address: string;
	port: number;
	isWindows: boolean;
}): ConfirmDialogOptions {
	const host = a.address.includes(":") ? `[${a.address}]` : a.address;
	const lines = [FULL_LOGIN_TEXT, `Skein will listen on ${host}:${a.port}.`];
	if (isAllAddresses(a.address)) lines.push(ALL_NETWORKS_TEXT);
	if (a.isWindows) {
		lines.push(
			"Other computers may be blocked by Windows Firewall without any message. This page says how to check.",
		);
	}
	return {
		title: "Let other computers connect?",
		message: lines.join("\n\n"),
		confirmLabel: "Turn on",
		kind: "warning",
	};
}

const count = (n: number): string => `${n} connected ${n === 1 ? "device" : "devices"}`;

/** The names of the connected devices, or their number when unknown. */
function connectedText(devices: readonly DeviceEntry[] | null, connected: number): string {
	const names = (devices ?? []).filter((d) => d.connections > 0).map((d) => deviceName(d.name));
	return names.length > 0 ? names.join("\n") : count(connected);
}

const disconnectsText = (devices: readonly DeviceEntry[] | null, connected: number): string =>
	`This disconnects:\n${connectedText(devices, connected)}\n\nPairings are kept.`;

const UNCHECKED_TEXT =
	"Skein could not check whether devices are connected. Any that are will be disconnected.\n\nPairings are kept.";

export function turnOffConfirm(
	devices: readonly DeviceEntry[] | null,
	connected: number,
): ConfirmDialogOptions {
	return {
		title: "Stop accepting connections?",
		message: disconnectsText(devices, connected),
		confirmLabel: "Turn off",
		kind: "warning",
	};
}

/** The question before turning off, or null when nobody is cut off. `fresh`
 *  is null when the status could not be read just now. */
export function turnOffQuestion(
	fresh: AcceptStatus | null,
	devices: readonly DeviceEntry[] | null,
): ConfirmDialogOptions | null {
	if (fresh === null) {
		return { ...turnOffConfirm(null, 0), message: UNCHECKED_TEXT };
	}
	const n = fresh.connectedDevices;
	return n > 0 ? turnOffConfirm(devices, n) : null;
}

/** The error to keep once a valid port is entered. */
export const withoutPortError = (error: string | null): string | null =>
	error === acceptErrorText("invalid_port") ? null : error;

export type ListenerChange = { address: string } | { port: number };

/** The question before a new address or port on a listener that is on, or
 *  null when it can be saved at once. `fresh` is null when the status could
 *  not be read just now; `last` is the one read before. */
export function rebindQuestion(
	fresh: AcceptStatus | null,
	last: AcceptStatus,
	devices: readonly DeviceEntry[] | null,
	change: ListenerChange,
): ConfirmDialogOptions | null {
	if (!(fresh ?? last).enabled) return null;
	const lines: string[] = [];
	if (fresh === null) lines.push(UNCHECKED_TEXT);
	else if (fresh.connectedDevices > 0) {
		lines.push(disconnectsText(devices, fresh.connectedDevices));
	}
	if ("address" in change && isAllAddresses(change.address)) lines.push(ALL_NETWORKS_TEXT);
	if (lines.length === 0) return null;
	return {
		title: "address" in change ? "Change the address?" : "Change the port?",
		message: lines.join("\n\n"),
		confirmLabel: "Change",
		kind: "warning",
	};
}

/** Why the switch cannot be used, or null. */
export function switchBlocked(s: AcceptStatus, address: string): string | null {
	if (s.setByStartCommand) return START_COMMAND_TEXT;
	if (!s.enabled && address === "") return "Choose an address below first.";
	return null;
}
