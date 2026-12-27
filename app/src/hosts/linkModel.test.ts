import { describe, expect, it } from "vitest";
import {
	type LinkInput,
	linkInputFor,
	linkReasonText,
	linkRow,
	REVOKE_PENDING_TEXT,
	removeConfirmText,
	roomsConfirmHolds,
} from "./linkModel.ts";
import type { HostView, PeerEntry, PeerLinkState } from "./types.ts";

const host: HostView = {
	daemonId: "b",
	name: "Box",
	address: "box.local",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "d",
	enabled: true,
	state: { state: "connected", instanceId: "i", build: "x", generation: 1 },
};
const offline: HostView = { ...host, state: { state: "reconnecting" } };
const disabled: HostView = { ...host, enabled: false, state: null };

const entry = (over: Partial<PeerEntry> = {}): PeerEntry => ({
	daemonId: "b",
	label: "Box",
	direction: "dialed",
	state: "live",
	roomsAllowed: false,
	changedMs: 1,
	...over,
});

const input = (over: Partial<LinkInput> = {}): LinkInput => ({
	...base(over),
	// The dialed entry covers the rooms switch too, unless a case says otherwise.
	localGrants:
		over.localGrants ??
		("localEntry" in over ? (over.localEntry ? [over.localEntry] : []) : [entry()]),
});

const base = (over: Partial<LinkInput>): LinkInput => ({
	host,
	localEntry: entry(),
	localGrants: [entry()],
	remoteGrants: [entry({ daemonId: "a", direction: "accepted" })],
	localKnown: true,
	localError: null,
	remoteKnown: true,
	remoteError: null,
	...over,
});

describe("linkRow state", () => {
	it.each<[PeerLinkState, string, string]>([
		["connecting", "connecting", "busy"],
		["live", "linked", "ok"],
		["offline", "offline", "warn"],
		["paused", "paused", "off"],
		["incompatible", "version mismatch", "warn"],
		["refused", "refused", "warn"],
	])("%s", (state, label, tone) => {
		const row = linkRow(input({ localEntry: entry({ state }) }));
		expect(row).toMatchObject({ linked: true, label, tone });
		expect(row.linkAgain !== undefined).toBe(state === "refused");
	});

	it("says why a paused link is paused without calling it an error", () => {
		const row = linkRow(input({ host: disabled, localEntry: entry({ state: "paused" }) }));
		expect(row.detail).toBe("Paused because the host is turned off.");
		expect(row.tone).toBe("off");
		expect(linkRow(input({ localEntry: entry({ state: "paused" }) })).detail).toBe(
			"The link is paused.",
		);
	});

	it("is not linked, checking or unknown without an entry", () => {
		const none = { localEntry: undefined };
		expect(linkRow(input(none))).toMatchObject({ linked: false, label: "not linked" });
		expect(linkRow(input({ ...none, localKnown: false })).label).toBe("checking");
		const failed = linkRow(input({ ...none, localKnown: false, localError: "boom" }));
		expect(failed).toMatchObject({ label: "unknown", tone: "warn" });
		expect(failed.error).toBe("Could not read the link state: boom");
		expect(failed.link).toMatchObject({ disabled: true });
	});
});

describe("linkRow controls", () => {
	it("needs a connected host to turn the link on, never to turn it off", () => {
		const none = { localEntry: undefined };
		expect(linkRow(input(none)).link).toEqual({ checked: false, disabled: false });
		expect(linkRow(input({ ...none, host: offline })).link.why).toBe(
			"Connect to the host to link.",
		);
		expect(linkRow(input({ ...none, host: disabled })).link.why).toBe("Turn the host on to link.");
		expect(linkRow(input({ host: disabled })).link).toEqual({ checked: true, disabled: false });
		expect(linkRow(input({ host: offline })).link.disabled).toBe(false);
	});

	it("offers link again only usable with the host connected", () => {
		const localEntry = entry({ state: "refused", reason: "revoked" });
		expect(linkRow(input({ localEntry })).linkAgain).toEqual({ disabled: false });
		expect(linkRow(input({ localEntry, host: offline })).linkAgain?.disabled).toBe(true);
	});

	it("lets rooms in be set on any link, and only on a link", () => {
		const localEntry = entry({ roomsAllowed: true });
		expect(linkRow(input({ localEntry, host: disabled })).roomsIn).toEqual({
			checked: true,
			disabled: false,
		});
		expect(linkRow(input({ localEntry: undefined })).roomsIn).toEqual({
			checked: false,
			disabled: true,
			why: "Link the daemons first.",
		});
	});

	it("shows the host's switch for rooms out", () => {
		const theirs = entry({ daemonId: "a", direction: "accepted", roomsAllowed: true });
		expect(linkRow(input({ remoteGrants: [theirs] })).roomsOut).toEqual({
			checked: true,
			disabled: false,
		});
	});

	it.each<[string, Partial<LinkInput>, string]>([
		["no link", { localEntry: undefined, remoteGrants: [] }, "Link the daemons first."],
		["host off", { host: disabled }, "Turn the host on to change this."],
		["host offline", { host: offline }, "Connect to the host to change this."],
		["loading", { remoteKnown: false }, "Reading from the host."],
		[
			"failed",
			{ remoteKnown: false, remoteError: "boom" },
			"Could not read this from the host: boom",
		],
		["no entry", { remoteGrants: [] }, "The host does not know this link."],
	])("disables rooms out: %s", (_name, over, why) => {
		expect(linkRow(input(over)).roomsOut).toMatchObject({ disabled: true, why });
	});

	it("notes a pending revoke", () => {
		expect(linkRow(input()).revokeNote).toBeUndefined();
		expect(linkRow(input({ host: { ...host, revokePending: true } })).revokeNote).toBe(
			REVOKE_PENDING_TEXT,
		);
	});
});

describe("rooms with links in both directions", () => {
	const list = (peers: PeerEntry[]) => ({ peers, known: true, loading: false, error: null });
	const rowFor = (here: PeerEntry[], there: PeerEntry[]) =>
		linkRow(linkInputFor(host, { localId: "a", local: list(here), hosts: { b: list(there) } }));
	const dialed = (daemonId: string, roomsAllowed = false) => entry({ daemonId, roomsAllowed });
	const accepted = (daemonId: string, roomsAllowed = false) =>
		entry({ daemonId, direction: "accepted", roomsAllowed });

	it.each([
		["dialed", [dialed("b", true), accepted("b")]],
		["accepted", [dialed("b"), accepted("b", true)]],
	])("rooms in is on when this computer's %s entry allows it", (_name, here) => {
		expect(rowFor(here, []).roomsIn).toEqual({ checked: true, disabled: false });
	});

	it.each([
		["dialed", [dialed("a", true), accepted("a")]],
		["accepted", [dialed("a"), accepted("a", true)]],
	])("rooms out is on when the host's %s entry allows it", (_name, there) => {
		expect(rowFor([dialed("b")], there).roomsOut).toEqual({ checked: true, disabled: false });
	});

	it("shows and allows both switches when only the host dials", () => {
		const row = rowFor([accepted("b", true)], [dialed("a")]);
		expect(row).toMatchObject({ linked: false, showRoomsIn: true, showRoomsOut: true });
		expect(row.roomsIn).toEqual({ checked: true, disabled: false });
		expect(row.roomsOut).toEqual({ checked: false, disabled: false });
		expect(row.link.checked).toBe(false);
	});

	it("ignores a dead credential, and shows nothing without an entry", () => {
		const dead = (id: string) => ({ ...accepted(id, true), state: "refused" as const });
		expect(rowFor([dead("b")], [dead("a")])).toMatchObject({
			showRoomsIn: false,
			showRoomsOut: false,
		});
		expect(rowFor([accepted("c", true)], []).showRoomsIn).toBe(false);
	});
});

describe("linkReasonText", () => {
	it.each([
		"unauthorized",
		"revoked",
		"expired",
		"replaced",
		"key_mismatch",
		"bad_endpoint",
		"tls_setup",
		"self_link",
		"wrong_daemon",
		"peer_scope",
		"refused",
		"bad_peer_file",
	])("has its own text for %s", (reason) => {
		expect(linkReasonText(reason)).not.toContain(`"${reason}"`);
		expect(linkReasonText(reason).length).toBeGreaterThan(20);
	});

	it("includes an unknown reason, and copes with none", () => {
		expect(linkReasonText("brand_new")).toBe('The reason was "brand_new". Link again.');
		expect(linkReasonText("toString")).toContain('"toString"');
		expect(linkReasonText(undefined)).toBe("No reason was given. Link again.");
	});
});

describe("linkInputFor", () => {
	const list = (peers: PeerEntry[]) => ({ peers, known: true, loading: false, error: null });
	const theirs = entry({ daemonId: "a", direction: "accepted" });

	it("picks the dialed entry here and the live accepted one there", () => {
		const i = linkInputFor(host, {
			localId: "a",
			local: list([entry({ direction: "accepted" }), entry()]),
			hosts: { b: list([{ ...theirs, state: "refused" }, theirs]) },
		});
		expect(i.localEntry?.direction).toBe("dialed");
		expect(i.remoteGrants).toEqual([theirs]);
		expect(i.remoteKnown).toBe(true);
	});

	it("skips dead credentials and knows nothing without the local id", () => {
		const s = {
			localId: "a",
			local: list([]),
			hosts: { b: list([{ ...theirs, state: "refused" as const }]) },
		};
		expect(linkInputFor(host, s).remoteGrants).toEqual([]);
		expect(linkInputFor(host, { ...s, localId: null }).remoteKnown).toBe(false);
		expect(linkInputFor(host, { ...s, hosts: {} }).remoteKnown).toBe(false);
	});
});

describe("roomsConfirmHolds", () => {
	it("holds while linked with the switch off and usable", () => {
		const row = linkRow(input());
		expect(roomsConfirmHolds(row, "roomsIn")).toBe(true);
		expect(roomsConfirmHolds(row, "roomsOut")).toBe(true);
	});

	it("closes when the link goes, the switch is disabled or already on", () => {
		const gone = linkRow(input({ localEntry: undefined }));
		expect(roomsConfirmHolds(gone, "roomsIn")).toBe(false);
		const down = linkRow(input({ host: offline }));
		expect(roomsConfirmHolds(down, "roomsOut")).toBe(false);
		expect(roomsConfirmHolds(down, "roomsIn")).toBe(true);
		const on = linkRow(input({ localEntry: entry({ roomsAllowed: true }) }));
		expect(roomsConfirmHolds(on, "roomsIn")).toBe(false);
	});
});

describe("removeConfirmText", () => {
	const question = "Remove this host and its keychain token?";
	const plain = { before: question, command: null, after: "" };

	it("only asks when connected, or when there is no credential", () => {
		expect(removeConfirmText(host, true, "a")).toEqual(plain);
		expect(removeConfirmText(offline, false, "a")).toEqual(plain);
	});

	it("says how to revoke on the host when it cannot be told", () => {
		const text = removeConfirmText(offline, true, "a");
		expect(text.before).toContain("cannot be told now");
		expect(text.command).toBe("skeind peers revoke a");
		expect(removeConfirmText(disabled, true, "a")).toEqual(text);
		expect(removeConfirmText({ ...offline, revokePending: true }, false, "a")).toEqual(text);
	});

	it("names no id it does not know", () => {
		const text = removeConfirmText(offline, true, null);
		expect(text.command).toBe("skeind peers revoke");
		expect(text.after).toContain("this computer's daemon id");
	});
});
