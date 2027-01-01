// The addresses offered under "Accept connections" (#1210): what kind of
// network each one is on, their order, and the port. Pure.

import type { AcceptAddress } from "./types.ts";

export const ALL_ADDRESSES = "0.0.0.0";

export type AddressKind = "overlay" | "lan" | "public" | "loopback" | "all" | "missing";

export interface AddressOption {
	value: string;
	label: string;
	kind: AddressKind;
}

// VPN tunnels by the name of their interface.
const OVERLAY_INTERFACE = /^(tailscale|wireguard|zerotier|wg|zt|utun|tun)/i;

export const isAllAddresses = (address: string): boolean =>
	address === ALL_ADDRESSES || address === "::";

/** Only this computer itself can connect to such an address. */
export const isLoopback = (address: string): boolean => address === "::1" || /^127\./.test(address);

// 100.64.0.0/10: what Tailscale hands out, and what carriers use for NAT.
function isSharedRange(address: string): boolean {
	const [a = 0, b = 0] = address.split(".").map(Number);
	return !address.includes(":") && a === 100 && b >= 64 && b <= 127;
}

function isPrivate(address: string): boolean {
	if (address.includes(":")) return /^f[cd][0-9a-f]{2}:/i.test(address);
	const [a = 0, b = 0] = address.split(".").map(Number);
	return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

/** `iface` is null when the interface is not known; 100.64/10 is then taken
 *  for an overlay, as it cannot be told from carrier NAT. */
export function classifyAddress(
	address: string,
	iface: string | null,
): "overlay" | "lan" | "public" | "loopback" {
	if (isLoopback(address)) return "loopback";
	if (address.toLowerCase().startsWith("fd7a:115c:a1e0:")) return "overlay";
	const shared = isSharedRange(address);
	if (iface === null) return shared ? "overlay" : isPrivate(address) ? "lan" : "public";
	if (OVERLAY_INTERFACE.test(iface)) return shared || isPrivate(address) ? "overlay" : "public";
	return isPrivate(address) ? "lan" : "public";
}

const ORDER = { overlay: 0, lan: 1, public: 2, loopback: 3 } as const;

/** Private overlays first, "all addresses" last. A stored address that is not
 *  in `addresses` stays selectable; `addresses` is null until they are read.
 *  Under a start command (`--listen`) it is not called unavailable. */
export function addressOptions(
	addresses: readonly AcceptAddress[] | null,
	stored: string | undefined,
	byStartCommand = false,
): AddressOption[] {
	const found = (addresses ?? [])
		.map((a) => {
			const kind = classifyAddress(a.address, a.interface);
			const note = kind === "overlay" ? ", recommended" : "";
			return { value: a.address, label: `${a.address} (${a.interface})${note}`, kind };
		})
		.sort((x, y) => ORDER[x.kind] - ORDER[y.kind]);
	const options: AddressOption[] = found.filter(
		(o, i) => found.findIndex((other) => other.value === o.value) === i,
	);
	if (stored !== undefined && !isAllAddresses(stored) && !options.some((o) => o.value === stored)) {
		const kind = classifyAddress(stored, null);
		const gone = addresses !== null && !byStartCommand && kind !== "loopback";
		options.push(
			gone
				? { value: stored, label: `${stored} (not available now)`, kind: "missing" }
				: { value: stored, label: stored, kind },
		);
	}
	options.push({ value: ALL_ADDRESSES, label: `All addresses (${ALL_ADDRESSES})`, kind: "all" });
	if (stored === "::") options.push({ value: "::", label: "All addresses (::)", kind: "all" });
	return options;
}

/** The address to show: the stored one, else the first private overlay one.
 *  Nothing else is chosen for the user. */
export function selectedAddress(
	options: readonly AddressOption[],
	stored: string | undefined,
): string {
	return stored ?? options.find((o) => o.kind === "overlay")?.value ?? "";
}

/** What to say under the chosen address. */
export function addressNote(option: AddressOption | undefined): string | null {
	switch (option?.kind) {
		case "overlay":
			return "Recommended: a private network address, which only computers on that network can reach.";
		case "lan":
			return "Anyone on this local network can reach the port.";
		case "loopback":
			return "Only this computer can connect to this address.";
		case "public":
			if (isSharedRange(option.value)) {
				return "This looks like an address shared by your internet provider (carrier-grade NAT), not a private network. Others on the provider's network may reach the port.";
			}
			return "Anyone who can reach this public address, possibly the whole internet, can reach the port.";
		case "all":
			return "Warning: every network this computer joins, also public Wi-Fi, can reach the port.";
		case "missing":
			return "This computer does not have this address now. Skein keeps trying to use it.";
		default:
			return null;
	}
}

/** 1 to 65535, or null. */
export function parsePort(text: string): number | null {
	const t = text.trim();
	if (!/^[0-9]{1,5}$/.test(t)) return null;
	const port = Number(t);
	return port >= 1 && port <= 65535 ? port : null;
}

export interface AddressDraft {
	value: string;
	/** The stored address the choice was made against. */
	base: string | undefined;
}

/** What choosing `next` does: while accepting is on it is only a draft, so the
 *  listener is not moved by stepping through the list. */
export function chooseDraft(
	stored: { enabled: boolean; address?: string },
	next: string,
): { draft: AddressDraft | null; save: boolean } {
	if (!stored.enabled) return { draft: null, save: true };
	const same = next === stored.address;
	return { draft: same ? null : { value: next, base: stored.address }, save: false };
}

/** The draft still to be shown, or null: a change of the stored setting or a
 *  vanished option drops it. */
export function liveDraft(
	draft: AddressDraft | null,
	stored: { enabled: boolean; address?: string } | null,
	options: readonly AddressOption[],
): string | null {
	if (draft === null || !stored?.enabled) return null;
	if (draft.base !== stored.address || draft.value === stored.address) return null;
	return options.some((o) => o.value === draft.value) ? draft.value : null;
}
