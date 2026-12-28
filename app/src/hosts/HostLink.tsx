// The daemon-link rows of a host card (#1110): the link and the two rooms
// switches. What each shows is decided in linkModel.ts. A switch only moves
// once the daemon's list says so.

import { useState, useSyncExternalStore } from "react";
import { SettingsRow } from "../settings/SettingsRows.tsx";
import { SettingsSwitch } from "../settings/SettingsSwitch.tsx";
import { hostsSetLinked, peersSetRooms } from "./api.ts";
import { hostsStore } from "./appHostsStore.ts";
import { peerLinksStore } from "./appPeerLinksStore.ts";
import { linkInputFor, linkRow, type RoomsDirection, roomsConfirmHolds } from "./linkModel.ts";
import { RoomsRow } from "./RoomsRow.tsx";
import type { HostView } from "./types.ts";
import "./HostLink.css";

const Note = ({ text }: { text: string | undefined }) =>
	text === undefined ? null : <span className="sk-link-note">{text}</span>;

export const HostLink = ({
	host,
	busy,
	run,
}: {
	host: HostView;
	/** An action of this card is running. */
	busy: boolean;
	/** The card's one-at-a-time runner; it shows a rejection. */
	run: (f: () => Promise<void>) => Promise<void>;
}) => {
	const links = useSyncExternalStore(peerLinksStore.subscribe, peerLinksStore.getSnapshot);
	const row = linkRow(linkInputFor(host, links));
	const [confirming, setConfirming] = useState<RoomsDirection | null>(null);
	if (confirming !== null && !roomsConfirmHolds(row, confirming)) setConfirming(null);
	const { daemonId, name } = host;
	// Held while a list reloads, so a switch is not used on the old answer.
	const localHeld = busy || links.local.loading;
	const remoteHeld = busy || (links.hosts[daemonId]?.loading ?? false);

	const setLinked = (linked: boolean): void =>
		void run(async () => {
			try {
				hostsStore.upsert(await hostsSetLinked(daemonId, linked));
			} finally {
				peerLinksStore.reload();
				peerLinksStore.reload(daemonId);
			}
		});

	const setRoomsIn = (allowed: boolean): void =>
		void run(async () => {
			try {
				await peersSetRooms({ daemonId, allowed });
			} finally {
				peerLinksStore.reload();
			}
		});

	const setRoomsOut = (allowed: boolean): void => {
		const { localId } = links;
		// The switch is disabled until the local id is known.
		if (localId === null) return;
		void run(async () => {
			try {
				await peersSetRooms({ daemon: daemonId, daemonId: localId, allowed });
			} finally {
				peerLinksStore.reload(daemonId);
			}
		});
	};

	const linkId = `host-link-${daemonId}`;
	return (
		<>
			<SettingsRow
				label="Link daemons"
				help={
					<>
						This computer's daemon keeps its own connection to {name}, also when Skein's window is
						closed. Turning it off revokes the link credential on the host.
						{/* Update when agents can open rooms over the link (#1114). */}
						{
							" Agents on the two machines can send each other mail and see each other's rooms, folder paths included. They cannot open or close them yet."
						}
						<Note text={row.detail} />
						<Note text={row.link.why} />
						<Note text={row.linkAgain?.why} />
						<Note text={row.revokeNote} />
					</>
				}
				switchId={linkId}
				control={
					<div className="sk-hosts-actions">
						<span className="sk-host-state">
							<span className={`sk-host-dot ${row.tone}`} aria-hidden="true" />
							{row.label}
						</span>
						{row.linkAgain && (
							<button
								type="button"
								className="sk-btn"
								disabled={localHeld || row.linkAgain.disabled}
								aria-label={`Link again with ${name}`}
								onClick={() => setLinked(true)}
							>
								Link again
							</button>
						)}
						<SettingsSwitch
							id={linkId}
							checked={row.link.checked}
							disabled={localHeld || row.link.disabled}
							onChange={setLinked}
						/>
					</div>
				}
			/>
			{row.error !== undefined && (
				<div className="sk-hosts-error" role="alert">
					{row.error}
				</div>
			)}
			{row.showRoomsIn && (
				<RoomsRow
					id={`host-roomsIn-${daemonId}`}
					label={`${name} may open rooms on this computer`}
					help={`It has no effect yet: a choice made now applies once agents can open rooms on another machine. ${name} can then start agents here, and an agent can run any command as your user. That gives ${name} full control of this account, which also reaches the other hosts this computer is paired with. Turn it on only for a machine you trust completely.`}
					control={row.roomsIn}
					held={localHeld}
					asking={confirming === "roomsIn"}
					question={`Give ${name} full control of this account?`}
					allowName={`Allow ${name} to open rooms on this computer`}
					keepName={`Keep off: ${name} opening rooms on this computer`}
					onAsk={() => setConfirming("roomsIn")}
					onCancel={() => setConfirming(null)}
					onSet={setRoomsIn}
				/>
			)}
			{row.showRoomsOut && (
				<RoomsRow
					id={`host-roomsOut-${daemonId}`}
					label={`This computer may open rooms on ${name}`}
					help={`It has no effect yet: a choice made now applies once agents can open rooms on another machine. This computer can then start agents on ${name}, and an agent can run any command as the user skeind runs as there. That gives this computer full control of that account. Turn it on only if you trust this computer completely.`}
					control={row.roomsOut}
					held={remoteHeld}
					asking={confirming === "roomsOut"}
					question={`Give this computer full control of skeind's account on ${name}?`}
					allowName={`Allow this computer to open rooms on ${name}`}
					keepName={`Keep off: this computer opening rooms on ${name}`}
					onAsk={() => setConfirming("roomsOut")}
					onCancel={() => setConfirming(null)}
					onSet={setRoomsOut}
				/>
			)}
		</>
	);
};
